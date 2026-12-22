import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createTestServer } from './test-server.mjs';

globalThis.location = new URL('http://localhost/');
globalThis.window = new EventTarget();
const server = await createTestServer();
const cursor = await server.ssrLoadModule('/src/lib/webrtc/cursor.ts');

function frame(msgType, payload) {
  const out = new Uint8Array(2 + payload.length);
  new DataView(out.buffer).setUint16(0, msgType, true);
  out.set(payload, 2);
  return out;
}

function shapeImageFrame(id, width, height, hotspotX, hotspotY, scale = 100, rgbaFill = 0xff) {
  const payload = new Uint8Array(20 + width * height * 4);
  const view = new DataView(payload.buffer);
  payload[0] = 1; // version
  payload[1] = 3; // Image
  view.setUint32(4, id, true);
  view.setUint16(8, width, true);
  view.setUint16(10, height, true);
  view.setUint16(12, hotspotX, true);
  view.setUint16(14, hotspotY, true);
  payload[16] = 1; // FORMAT_RGBA
  view.setUint16(18, scale, true);
  payload.fill(rgbaFill, 20);
  return frame(cursor.CURSOR_SHAPE_MESSAGE_TYPE, payload);
}

function shapeSimpleFrame(kind, id = 0) {
  const payload = new Uint8Array(8);
  payload[0] = 1;
  payload[1] = kind;
  new DataView(payload.buffer).setUint32(4, id, true);
  return frame(cursor.CURSOR_SHAPE_MESSAGE_TYPE, payload);
}

function positionFrame(visible, xNorm, yNorm, seq) {
  const payload = new Uint8Array(12);
  const view = new DataView(payload.buffer);
  payload[0] = 1;
  payload[1] = visible ? 1 : 0;
  view.setUint16(2, xNorm, true);
  view.setUint16(4, yNorm, true);
  view.setUint32(8, seq, true);
  return frame(cursor.CURSOR_POSITION_MESSAGE_TYPE, payload);
}

const fakeEncoder = (img) => {
  const m = cursor.logicalCursorMetrics(img);
  const url = `data:image/png;base64,fake_${img.width}x${img.height}_${img.rgba[0]}`;
  return {
    overlayUrl: url,
    width: m.width,
    height: m.height,
    hotspotX: m.hotspotX,
    hotspotY: m.hotspotY,
    css: `url("${url}") ${m.hotspotX} ${m.hotspotY}, auto`,
  };
};

test('decodes valid 0x5541 shape and 0x5542 position frames and rejects malformed ones', () => {
  assert.deepEqual(cursor.decodeCursorFrame(shapeSimpleFrame(0, 0)), { kind: 'shape', shape: { type: 'hide' } });
  assert.deepEqual(cursor.decodeCursorFrame(shapeSimpleFrame(1, 0)), { kind: 'shape', shape: { type: 'default' } });
  assert.deepEqual(cursor.decodeCursorFrame(shapeSimpleFrame(2, 7)), { kind: 'shape', shape: { type: 'show', id: 7 } });

  const img = cursor.decodeCursorFrame(shapeImageFrame(42, 4, 6, 1, 2, 200, 0xaa));
  assert.equal(img?.kind, 'shape');
  assert.equal(img?.shape.type, 'image');
  assert.equal(img?.shape.id, 42);
  assert.equal(img?.shape.image.width, 4);
  assert.equal(img?.shape.image.height, 6);
  assert.equal(img?.shape.image.hotspotX, 1);
  assert.equal(img?.shape.image.hotspotY, 2);
  assert.equal(img?.shape.image.scale, 200);
  assert.equal(img?.shape.image.rgba.length, 4 * 6 * 4);

  const pos = cursor.decodeCursorFrame(positionFrame(true, 32768, 16384, 99));
  assert.deepEqual(pos, { kind: 'position', position: { visible: true, xNorm: 32768, yNorm: 16384, seq: 99 } });

  // Malformed: hide with non-zero id, show with zero id, oversized edge, hotspot out of bounds, truncated pixels.
  assert.equal(cursor.decodeCursorFrame(shapeSimpleFrame(0, 1)), null);
  assert.equal(cursor.decodeCursorFrame(shapeSimpleFrame(2, 0)), null);
  assert.equal(cursor.decodeCursorFrame(shapeImageFrame(1, 97, 4, 0, 0)), null);
  assert.equal(cursor.decodeCursorFrame(shapeImageFrame(1, 4, 4, 4, 0)), null);
  assert.equal(cursor.decodeCursorFrame(shapeImageFrame(1, 4, 4, 0, 0).subarray(0, 25)), null);
  assert.equal(cursor.decodeCursorFrame(new Uint8Array([0x99, 0x99, 1, 0])), null);
});

test('logicalCursorMetrics scales host HiDPI images back to CSS pixels', () => {
  assert.deepEqual(cursor.logicalCursorMetrics({ width: 64, height: 64, hotspotX: 16, hotspotY: 8, scale: 200 }), {
    width: 32,
    height: 32,
    hotspotX: 8,
    hotspotY: 4,
    scale: 200,
  });
  assert.deepEqual(cursor.logicalCursorMetrics({ width: 32, height: 32, hotspotX: 0, hotspotY: 0, scale: 100 }), {
    width: 32,
    height: 32,
    hotspotX: 0,
    hotspotY: 0,
    scale: 100,
  });
});

test('CursorController caches 32 LRU shapes, drops stale position seqs, and debounces Hide', async () => {
  let changes = 0;
  const ctrl = new cursor.CursorController(() => changes++, fakeEncoder, 25);
  assert.equal(ctrl.active, false);
  assert.equal(ctrl.css, '');
  assert.equal(ctrl.overlay, null);

  // First image activates local cursor and populates CSS + overlay once positioned.
  assert.equal(ctrl.apply(shapeImageFrame(1, 32, 32, 4, 6, 200, 1)), true);
  assert.equal(ctrl.active, true);
  assert.match(ctrl.css, /^url\("data:image\/png;base64,fake_32x32_1"\) 2 3, auto$/);
  assert.equal(ctrl.overlay, null, 'no position yet');

  assert.equal(ctrl.apply(positionFrame(true, 32768, 65535, 10)), true);
  assert.equal(ctrl.overlay?.xNorm, 32768);
  assert.equal(ctrl.overlay?.width, 16);

  // Stale / duplicate sequence numbers are dropped (including wraparound).
  assert.equal(ctrl.apply(positionFrame(true, 100, 100, 10)), false);
  assert.equal(ctrl.apply(positionFrame(true, 100, 100, 9)), false);
  assert.equal(ctrl.overlay?.xNorm, 32768);
  assert.equal(cursor.isNewerSeq(0, 0xffff_ffff), true);
  assert.equal(cursor.isNewerSeq(0xffff_ffff, 0), false);

  // Brief Hide cancelled by a Show before hideDelayMs never switches css to 'none'.
  ctrl.apply(shapeSimpleFrame(0, 0));
  assert.notEqual(ctrl.css, 'none');
  ctrl.apply(shapeSimpleFrame(2, 1));
  await new Promise((r) => setTimeout(r, 40));
  assert.notEqual(ctrl.css, 'none');

  // Sustained Hide hides both CSS cursor and overlay after hideDelayMs.
  ctrl.apply(shapeSimpleFrame(0, 0));
  await new Promise((r) => setTimeout(r, 45));
  assert.equal(ctrl.css, 'none');
  assert.equal(ctrl.overlay, null);

  // LRU eviction keeps the 32 most recent ids and evicts the oldest untouched id.
  for (let id = 2; id <= 34; id++) {
    ctrl.apply(shapeImageFrame(id, 4, 4, 0, 0, 100, id));
  }
  // id 1 and id 2 were evicted (33 entries inserted after 1: 3..34 remain).
  ctrl.apply(shapeSimpleFrame(2, 1));
  assert.equal(ctrl.css, '', 'evicted id falls back cleanly to default cursor');
  ctrl.apply(shapeSimpleFrame(2, 34));
  assert.match(ctrl.css, /fake_4x4_34/);

  ctrl.reset();
  assert.equal(ctrl.active, false);
  assert.equal(ctrl.css, '');
  assert.equal(ctrl.overlay, null);
  assert.ok(changes > 0);
});

test('overlayPosition maps normalized coordinates accurately inside letterboxed and AV1-cropped video', () => {
  // 1920x1080 video inside a 1000x1000 box at (0, 0): video renders 1000x562.5 with 218.75 px top/bottom bars.
  const box = { left: 0, top: 0, width: 1000, height: 1000 };
  const video = { width: 1920, height: 1080 };
  const center = cursor.overlayPosition(65535 / 2, 65535 / 2, box, video);
  assert.ok(Math.abs(center.x - 500) < 0.01 && Math.abs(center.y - 500) < 0.01, JSON.stringify(center));

  const topLeft = cursor.overlayPosition(0, 0, box, video);
  assert.ok(Math.abs(topLeft.x - 0) < 0.01 && Math.abs(topLeft.y - 218.75) < 0.01, JSON.stringify(topLeft));

  // AMD AV1 padded 1920x1082 with shown 1920x1080: yNorm=65535 lands on the visible 1080 bottom, not the 2px padding.
  const padded = cursor.overlayPosition(65535, 65535, { left: 0, top: 0, width: 1920, height: 1082 }, { width: 1920, height: 1082 }, { width: 1920, height: 1080 });
  assert.ok(Math.abs(padded.x - 1920) < 0.01 && Math.abs(padded.y - 1080) < 0.01, JSON.stringify(padded));
});

test('Default shape clears lastPos so a restarted cursor session with low seq is accepted', () => {
  const ctrl = new cursor.CursorController(undefined, fakeEncoder, 0);
  ctrl.apply(shapeImageFrame(1, 16, 16, 0, 0, 100, 1));
  assert.equal(ctrl.apply(positionFrame(true, 10000, 20000, 500)), true);
  assert.equal(ctrl.overlay?.xNorm, 10000);

  // Owner disables client cursor -> host sends Default; lastPos must clear.
  assert.equal(ctrl.apply(shapeSimpleFrame(1, 0)), true);
  assert.equal(ctrl.css, '');
  assert.equal(ctrl.overlay, null);

  // Owner re-enables client cursor -> pos_seq restarts at 1 and must NOT be dropped as stale.
  ctrl.apply(shapeImageFrame(2, 16, 16, 0, 0, 100, 2));
  assert.equal(ctrl.apply(positionFrame(true, 30000, 40000, 1)), true);
  assert.equal(ctrl.overlay?.xNorm, 30000);
  assert.equal(ctrl.overlay?.yNorm, 40000);
});

test('stream pages gate client cursor on fine pointers, sync overlay on video resize/fullscreen, and disable on quit', async () => {
  const { readFileSync } = await import('node:fs');
  const streamSrc = readFileSync(new URL('./src/pages/Stream.svelte', import.meta.url), 'utf8');
  assert.match(streamSrc, /matchMedia\('\(pointer: fine\)'\)\.matches[\s\S]*?current\.requestCursorShapes\(true, true\)/);

  for (const file of ['./src/guest/Guest.svelte', './src/play/Play.svelte']) {
    const src = readFileSync(new URL(file, import.meta.url), 'utf8');
    assert.match(src, /<video[^>]*onresize=\{syncCursor\}/, `${file} syncs cursor on video resize`);
    assert.match(src, /onfullscreenchange=\{\(\) => \{[\s\S]*?syncCursor\(\);[\s\S]*?\}\}/, `${file} syncs cursor on fullscreenchange`);
  }

  const playSrc = readFileSync(new URL('./src/play/Play.svelte', import.meta.url), 'utf8');
  const quitBody = playSrc.slice(playSrc.indexOf('async function quit()'), playSrc.indexOf('function focusFirst()'));
  assert.match(quitBody, /requestCursorShapes\(false, false\)/, 'Play.svelte disables cursor shapes on quit');
});
