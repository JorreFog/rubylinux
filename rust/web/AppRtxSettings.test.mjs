import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createTestServer } from './test-server.mjs';

const server = await createTestServer();
const { render } = await server.ssrLoadModule('svelte/server');
const { AppDraft } = await server.ssrLoadModule('/src/components/library/draft.svelte.ts');
const RtxSettings = (await server.ssrLoadModule('/src/components/library/RtxSettings.svelte')).default;
const app = extra => ({ name: 'Game', cmd: 'game.exe', 'working-dir': '', 'prep-cmd': [], uuid: 'a', ...extra });
const body = (draft, offered) => render(RtxSettings, { props: { draft, offered } }).body;
const ready = { state: 'ready', done: 0, total: 0, error: null, installed: true, outdated: false, nvidia_gpu: true };

test('an enhancement this PC offers shows its controls, a missing one says why', () => {
  const html = body(new AppDraft(app({})), {
    component: ready,
    rtx_hdr: false,
    rtx_video: true,
    errors: { rtx_hdr: 'the NVIDIA driver is too old' },
  });
  assert.match(html, /RTX HDR is unavailable on this PC/);
  assert.match(html, /the NVIDIA driver is too old/);
  assert.doesNotMatch(html, /Converts SDR games to HDR/);
  assert.match(html, /Use the host setting/);
  assert.match(html, /Strength/);
  assert.doesNotMatch(html, /experimental|beta|preview/i);
});

test('without the NVIDIA components the app says where to download them', () => {
  for (const state of ['missing', 'download', 'failed']) {
    const html = body(new AppDraft(app({})), {
      component: { ...ready, state, installed: false },
      rtx_hdr: false,
      rtx_video: false,
      errors: {},
    });
    assert.match(html, /Needs the NVIDIA components/, state);
    assert.match(html, /href="\/settings\/picture#integrations"/, state);
    assert.doesNotMatch(html, /unavailable on this PC|Converts SDR games to HDR/, state);
  }
});

test('an installed component keeps its controls while a download or check runs', () => {
  for (const state of ['download', 'check', 'failed']) {
    const html = body(new AppDraft(app({})), {
      component: { ...ready, state, outdated: state === 'download' },
      rtx_hdr: true,
      rtx_video: true,
      errors: {},
    });
    assert.doesNotMatch(html, /Needs the NVIDIA components/, state);
    assert.match(html, /Converts SDR games to HDR/, state);
    assert.match(html, /Use the host setting/, state);
  }
});

test('RTX HDR and RTX Video follow the host until set, persist explicit Off, and round-trip', () => {
  const draft = new AppDraft(app({}));
  assert.equal(draft.tristate('rtx-hdr'), '');
  assert.equal(draft.tristate('rtx-video'), '');
  assert.ok(!('rtx-hdr' in draft.record()));
  assert.ok(!('rtx-video' in draft.record()));

  // Explicit per-app Off must be stored as false rather than deleted (#236).
  draft.setTristate('rtx-hdr', 'off');
  draft.setTristate('rtx-video', 'off');
  const offRecord = draft.record();
  assert.equal(offRecord['rtx-hdr'], false);
  assert.equal(offRecord['rtx-video'], false);
  assert.equal(new AppDraft(offRecord).tristate('rtx-hdr'), 'off');
  assert.equal(new AppDraft(offRecord).tristate('rtx-video'), 'off');

  draft.setTristate('rtx-hdr', 'on');
  draft.app['rtx-video-intensity'] = 40;
  draft.app['rtx-video-scale'] = 75;
  assert.equal(draft.numberError('rtx-video-intensity'), '');
  assert.equal(draft.numberError('rtx-video-scale'), '');
  const record = draft.record();
  assert.equal(record['rtx-hdr'], true);
  assert.equal(record['rtx-video'], false);
  assert.equal(record['rtx-video-intensity'], 40);
  assert.equal(record['rtx-video-scale'], 75);
  draft.app['rtx-video-intensity'] = 101;
  assert.notEqual(draft.numberError('rtx-video-intensity'), '');
  draft.app['rtx-video-scale'] = 40;
  assert.notEqual(draft.numberError('rtx-video-scale'), '');
  draft.setTristate('rtx-hdr', '');
  draft.setTristate('rtx-video', '');
  assert.ok(!('rtx-hdr' in draft.record()));
  assert.ok(!('rtx-video' in draft.record()));
});
