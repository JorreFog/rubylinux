import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createTestServer } from './test-server.mjs';

globalThis.location = new URL('http://localhost/');
globalThis.window = new EventTarget();
const server = await createTestServer();
const { render } = await server.ssrLoadModule('svelte/server');
const UsbipDoctorPanel = (await server.ssrLoadModule('/src/components/maintenance/UsbipDoctorPanel.svelte')).default;

const baseProbe = {
  usb_forwarding_enabled: true,
  client_exe_path: 'C:\\Program Files\\USBip\\usbip.exe',
  client_exe_present: true,
  installed_version: '0.9.8.1',
  expected_version: '0.9.8.1',
  ude_service: { present: true, running: true, disabled: false, state: 'running' },
  filter_service: { present: false, running: false, disabled: false, state: 'not_installed' },
  vhci_devnodes: [{ hardware_id: 'ROOT\\USBIP_WIN2\\UDE', problem_code: 0, started: true }],
  legacy_vhci_leftovers: [],
  installer_bundle_present: true,
  active_streams: 0,
  active_usb_attachments: 0,
};

test('USB/IP doctor panel renders healthy state without a repair button', () => {
  const html = render(UsbipDoctorPanel, {
    props: {
      initial: {
        status: 'healthy',
        summary: 'USB/IP driver and virtual hub are healthy.',
        can_repair: false,
        repair_blocked_reason: null,
        findings: [
          {
            code: 'healthy',
            severity: 'ok',
            title: 'USB/IP driver stack is healthy',
            detail: 'usbip-win2 (0.9.8.1) is ready.',
            fixable: false,
          },
        ],
        plan: {
          clean_legacy_leftovers: false,
          enable_ude_service: false,
          restart_vhci_devnode: false,
          run_installer: false,
        },
        probe: baseProbe,
      },
    },
  }).body;
  assert.match(html, /Healthy/);
  assert.match(html, /USB\/IP driver stack is healthy/);
  assert.doesNotMatch(html, /Repair USB\/IP/);
  assert.doesNotMatch(html, /Experimental/);
});

test('USB/IP doctor panel renders findings and one-click repair action when issues exist', () => {
  const html = render(UsbipDoctorPanel, {
    props: {
      initial: {
        status: 'needs_repair',
        summary: '1 USB/IP issue found.',
        can_repair: true,
        repair_blocked_reason: null,
        findings: [
          {
            code: 'legacy_vhci_leftovers',
            severity: 'error',
            title: 'Stale legacy USB/IP filter or service detected',
            detail: 'Found legacy USB/IP leftovers (usbip_vhci (service)).',
            fixable: true,
          },
        ],
        plan: {
          clean_legacy_leftovers: true,
          enable_ude_service: false,
          restart_vhci_devnode: false,
          run_installer: false,
        },
        probe: { ...baseProbe, legacy_vhci_leftovers: ['usbip_vhci (service)'] },
      },
    },
  }).body;
  assert.match(html, /Needs repair/);
  assert.match(html, /Stale legacy USB\/IP filter or service detected/);
  assert.match(html, /Repair USB\/IP/);
  assert.match(html, /1 found/);
});
