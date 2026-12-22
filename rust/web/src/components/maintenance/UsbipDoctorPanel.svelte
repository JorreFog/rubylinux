<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../Badge.svelte';
  import Button from '../Button.svelte';
  import LoadState from '../LoadState.svelte';
  import Panel from '../Panel.svelte';
  import StatusPill from '../StatusPill.svelte';
  import { api, type UsbipDiagnosis, type UsbipFindingSeverity, type UsbipHealthStatus, type UsbipRepairOutcome } from '../../lib/api';
  import { confirm, failed, notify } from '../../lib/feedback.svelte';
  import { reason } from './util';

  let { initial = null }: { initial?: UsbipDiagnosis | null } = $props();

  let loaded = $state<UsbipDiagnosis | null>(null);
  const diagnosis = $derived(loaded ?? initial);
  let lastOutcome = $state<UsbipRepairOutcome | null>(null);
  let loadError = $state('');
  let checking = $state(false);
  let repairing = $state(false);

  const statusPill = (status: UsbipHealthStatus): { status: 'ready' | 'warning' | 'error' | 'idle'; label: string } => {
    switch (status) {
      case 'healthy':
        return { status: 'ready', label: 'Healthy' };
      case 'needs_repair':
        return { status: 'error', label: 'Needs repair' };
      case 'restart_required':
        return { status: 'warning', label: 'Restart required' };
      case 'not_installed':
        return { status: 'idle', label: 'Not installed' };
    }
  };

  const badgeTone = (severity: UsbipFindingSeverity): 'ok' | 'warn' | 'danger' => {
    if (severity === 'ok') return 'ok';
    if (severity === 'warning') return 'warn';
    return 'danger';
  };

  async function load() {
    checking = true;
    try {
      const response = await api.usb.doctor();
      loaded = response.diagnosis;
      loadError = '';
    } catch (error) {
      loadError = reason(error);
    } finally {
      checking = false;
    }
  }

  async function repair() {
    if (!diagnosis || repairing) return;
    const actionLabel = diagnosis.status === 'not_installed' ? 'Install USB/IP driver' : 'Repair USB/IP driver';
    const ok = await confirm({
      title: `${actionLabel}?`,
      message:
        'Rubylight will clean up stale legacy USB/IP entries, restart the virtual USB controller if needed, and run the verified bundled usbip-win2 installer. Make sure no streams are active.',
      confirm: diagnosis.status === 'not_installed' ? 'Install' : 'Repair',
    });
    if (!ok) return;
    repairing = true;
    try {
      const response = await api.usb.repairDoctor();
      lastOutcome = response.outcome;
      loaded = response.diagnosis;
      loadError = '';
      if (response.outcome.restart_required) {
        notify('USB/IP repair completed. Restart Windows to finish.', 'warn');
      } else {
        notify('USB/IP repair completed.', 'ok');
      }
    } catch (error) {
      failed('USB/IP repair failed', error);
    } finally {
      repairing = false;
    }
  }

  onMount(() => {
    if (!diagnosis) void load();
  });
</script>

<Panel
  id="usbip-doctor"
  title="USB/IP driver doctor"
  level={3}
  description="Inspects the shared usbip-win2 driver, virtual USB hub, and stale legacy filter leftovers for USB forwarding, Steam Deck controllers, and DualSense USB haptics."
>
  {#snippet actions()}
    {#if diagnosis}
      {@const pill = statusPill(diagnosis.status)}
      <StatusPill status={pill.status} label={pill.label} />
    {/if}
  {/snippet}

  {#if diagnosis}
    <div class="stack body">
      {#if loadError}
        <LoadState error={loadError} what="USB/IP health" stale onretry={load} />
      {/if}
      <p class="summary">{diagnosis.summary}</p>
      <dl class="facts">
        <dt>Driver version</dt>
        <dd>{diagnosis.probe.installed_version ?? 'Not installed'} (expected {diagnosis.probe.expected_version})</dd>
        <dt>usbip.exe client</dt>
        <dd>
          <Badge tone={diagnosis.probe.client_exe_present ? 'ok' : 'warn'}>
            {diagnosis.probe.client_exe_present ? 'Present' : 'Missing'}
          </Badge>
        </dd>
        <dt>usbip2_ude service</dt>
        <dd>
          <Badge tone={diagnosis.probe.ude_service.running ? 'ok' : diagnosis.probe.ude_service.present ? 'warn' : 'neutral'}>
            {diagnosis.probe.ude_service.present ? diagnosis.probe.ude_service.state : 'Not installed'}
          </Badge>
        </dd>
        <dt>Legacy leftovers</dt>
        <dd>
          <Badge tone={diagnosis.probe.legacy_vhci_leftovers.length === 0 ? 'ok' : 'danger'}>
            {diagnosis.probe.legacy_vhci_leftovers.length === 0 ? 'None' : `${diagnosis.probe.legacy_vhci_leftovers.length} found`}
          </Badge>
        </dd>
      </dl>

      <ul class="findings">
        {#each diagnosis.findings as finding, i (`${finding.code}-${i}`)}
          <li class="finding">
            <div class="finding-head">
              <Badge tone={badgeTone(finding.severity)}>{finding.severity}</Badge>
              <strong>{finding.title}</strong>
            </div>
            <p class="muted detail">{finding.detail}</p>
          </li>
        {/each}
      </ul>

      {#if lastOutcome && lastOutcome.steps.length > 0}
        <div class="outcome">
          <h4>Last repair</h4>
          <ul class="steps">
            {#each lastOutcome.steps as step}
              <li>{step}</li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if diagnosis.repair_blocked_reason}
        <p class="muted hint" role="status">{diagnosis.repair_blocked_reason}</p>
      {/if}

      <div class="row">
        {#if diagnosis.plan.clean_legacy_leftovers || diagnosis.plan.enable_ude_service || diagnosis.plan.restart_vhci_devnode || diagnosis.plan.run_installer}
          <Button
            variant="primary"
            busy={repairing}
            disabled={!diagnosis.can_repair || checking}
            onclick={repair}
          >
            {diagnosis.status === 'not_installed' ? 'Install USB/IP' : 'Repair USB/IP'}
          </Button>
        {/if}
        <Button icon="refresh" busy={checking} disabled={repairing} onclick={load}>Re-check</Button>
      </div>
    </div>
  {:else}
    <LoadState error={loadError} what="USB/IP driver health" onretry={load} />
  {/if}
</Panel>

<style>
  .summary {
    margin: 0;
    font-size: var(--text-sm);
  }
  .findings {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: var(--space-2);
  }
  .finding {
    padding: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    display: grid;
    gap: var(--space-1);
  }
  .finding-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .detail,
  .hint {
    margin: 0;
    font-size: var(--text-xs);
  }
  .outcome h4 {
    margin: 0 0 var(--space-1);
    font-size: var(--text-sm);
  }
  .steps {
    margin: 0;
    padding-left: var(--space-4);
    font-size: var(--text-xs);
  }
</style>
