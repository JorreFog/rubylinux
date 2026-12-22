import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createTestServer } from './test-server.mjs';

const server = await createTestServer();
const { marked, poll } = await server.ssrLoadModule('/src/lib/format.ts');
const { api } = await server.ssrLoadModule('/src/lib/api.ts');

test('polled requests say so, so a page left open does not keep the PC awake', async () => {
  globalThis.document = { visibilityState: 'visible' };
  const seen = [];
  globalThis.fetch = async (path, init) => {
    seen.push({ path, poll: init.headers['X-Rubylight-Poll'] ?? null });
    return new Response('{"status":true}', { status: 200 });
  };
  try {
    let done;
    const finished = new Promise((resolve) => (done = resolve));
    const stop = poll(async () => {
      await api.metadata();
      done();
    }, 60_000);
    await finished;
    stop();
    // What the user asks for is not a poll.
    await api.metadata();
    // A page's own timer (the Updates panel) marks its reload too.
    await marked(() => api.updates.state());
    assert.deepEqual(seen, [
      { path: '/api/metadata', poll: '1' },
      { path: '/api/metadata', poll: null },
      { path: '/api/updates', poll: '1' },
    ]);
  } finally {
    delete globalThis.fetch;
    delete globalThis.document;
  }
});

test('no page polls the host from a bare timer: requests go through poll() or marked()', () => {
  const sources = (dir) =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) return sources(path);
      return /\.(svelte|ts)$/.test(entry.name) ? [path] : [];
    });
  for (const path of sources(fileURLToPath(new URL('./src', import.meta.url)))) {
    const text = readFileSync(path, 'utf8');
    // A bare timer only ticks a clock; anything it fetched would keep the PC awake and run in a hidden tab.
    for (const match of text.matchAll(/setInterval\(/g)) {
      assert.match(text.slice(match.index), /^setInterval\(\(\) => \(now = Date\.now\(\)\), 1000\)/, path);
    }
  }
  // The co-op card's device list is fetched after the status's await, past the poll's own mark.
  const overview = readFileSync(new URL('./src/pages/Overview.svelte', import.meta.url), 'utf8');
  assert.match(overview, /await marked\(\(\) => api\.clients\.list\(\)\)/);
  // So are the invites, after the device guests' await: unmarked, an open Home kept the PC awake.
  assert.match(overview, /await marked\(\(\) => api\.sessionGuests\.invites\(\)\)/);
  assert.doesNotMatch(overview, /await api\.sessionGuests\.invites\(\)/);
});

test('poll() stopped while a task is in flight never schedules another timer', async () => {
  globalThis.document = { visibilityState: 'visible' };
  const realSetTimeout = globalThis.setTimeout;
  const scheduled = [];
  globalThis.setTimeout = (...args) => {
    scheduled.push(args);
    return realSetTimeout(...args);
  };
  try {
    // 1. Task resolves after stop() is called.
    let finish;
    let runs = 0;
    const stop = poll(
      () =>
        new Promise((resolve) => {
          runs++;
          finish = resolve;
        }),
      10,
    );
    assert.equal(runs, 1);
    stop();
    finish();
    await new Promise((resolve) => realSetTimeout(resolve, 25));
    assert.equal(runs, 1, 'no second run after stop() during in-flight task');
    assert.equal(scheduled.length, 0, 'no timer scheduled after stop() during resolved task');

    // 2. Task rejects after stop() is called.
    let fail;
    const stopReject = poll(
      () =>
        new Promise((_, reject) => {
          runs++;
          fail = reject;
        }),
      10,
    );
    assert.equal(runs, 2);
    stopReject();
    fail(new Error('network gone'));
    await new Promise((resolve) => realSetTimeout(resolve, 25));
    assert.equal(runs, 2);
    assert.equal(scheduled.length, 0, 'no timer scheduled after stop() during rejected task');
  } finally {
    globalThis.setTimeout = realSetTimeout;
    delete globalThis.document;
  }
});

test('Overview stops /api/metadata polling once encoder probing finishes and only refreshes idle visibility resume', () => {
  const overview = readFileSync(new URL('./src/pages/Overview.svelte', import.meta.url), 'utf8');
  assert.doesNotMatch(overview, /poll\(loadMetadata,\s*30_000\)/, 'no unconditional 30 s metadata poll');
  assert.match(overview, /encoder_status\.state === 'checking'/);
  assert.match(overview, /if \(!metadataNeedsPoll\(\)\)/);
  assert.match(overview, /document\.visibilityState === 'visible' && !live && !stopMetadata/);
  assert.match(overview, /void marked\(loadMetadata\)\.then\(syncMetadataPoll\)/);
  assert.match(overview, /document\.removeEventListener\('visibilitychange', onVisibility\)/);
});

test('GuestPanel and NvidiaPanel mark background polls and clean up on unmount', () => {
  const guestPanel = readFileSync(new URL('./src/components/stream/GuestPanel.svelte', import.meta.url), 'utf8');
  assert.match(guestPanel, /await marked\(\(\) => api\.guests\.internet\(\)\)/);
  assert.doesNotMatch(guestPanel, /await api\.guests\.internet\(\)/);
  assert.match(guestPanel, /onDestroy\(\(\) => \{\s*alive = false;\s*open = false;\s*asked\+\+;\s*clearReachWait\(\);\s*\}\)/);
  assert.match(guestPanel, /for \(let tries = 0; answer\.checking && alive && ask === asked && open; tries\+\+\)/);
  assert.match(guestPanel, /if \(!alive \|\| ask !== asked \|\| !open\) return;/);

  const nvidiaPanel = readFileSync(new URL('./src/components/maintenance/NvidiaPanel.svelte', import.meta.url), 'utf8');
  assert.doesNotMatch(nvidiaPanel, /setTimeout\(load,\s*\d+\)/, 'timer-scheduled polls must be marked');
  assert.match(nvidiaPanel, /setTimeout\(\(\) => void marked\(\(\) => load\(true\)\), 2000\)/);
  assert.match(nvidiaPanel, /setTimeout\(\(\) => void marked\(\(\) => load\(true\)\), 1000\)/);
  assert.match(nvidiaPanel, /\(asPoll \? marked\(refreshMetadata\) : refreshMetadata\(\)\)\.catch/);
  // Explicit user actions remain unmarked.
  assert.match(nvidiaPanel, /await api\.nvidiaComponent\.install\(\);\s*await load\(\);/);
  assert.match(nvidiaPanel, /onretry=\{load\}/);
});
