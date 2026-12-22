<script lang="ts">
  import { untrack } from 'svelte';
  import Button from '../Button.svelte';
  import Icon from '../Icon.svelte';
  import { api, type GameSettingsStatus } from '../../lib/api';
  import { confirm } from '../../lib/feedback.svelte';
  import { textRow, type AppDraft } from './draft.svelte';
  import {
    settingsFileError,
    settingsFilePaths,
    settingsRegistryError,
    settingsRegistryKeys,
  } from './settingsfiles';

  let { draft, id }: { draft: AppDraft; id: string } = $props();

  let status = $state<GameSettingsStatus | null>(null);
  let failure = $state('');
  /** Bumped after Put back now or Clear, to read the state again. */
  let reload = $state(0);
  let releasing = $state('');
  let releaseError = $state('');
  let clearing = $state('');
  let clearError = $state('');

  /** Detached commands start the game where the host may not see it close. */
  const detached = $derived(
    (settingsFilePaths(draft.settingsFiles.map((row) => row.value)).length > 0 ||
      settingsRegistryKeys(draft.settingsRegistry.map((row) => row.value)).length > 0) &&
      draft.detached.some((row) => row.value.trim()),
  );

  async function release(swap: string) {
    const ok = await confirm({
      title: 'Put the PC’s settings back now?',
      message: 'Close the game first: if it still runs, it writes its settings over the PC’s settings when it exits.',
      confirm: 'Put back now',
    });
    if (!ok) return;
    releasing = swap;
    releaseError = '';
    try {
      await api.gameSettings.release(swap);
      reload += 1;
    } catch (error) {
      releaseError = error instanceof Error ? error.message : String(error);
    } finally {
      releasing = '';
    }
  }

  async function clearDevice(deviceUuid: string, deviceName: string) {
    const uuid = draft.saved.uuid;
    if (!uuid) return;
    const ok = await confirm({
      title: `Clear saved settings for ${deviceName || deviceUuid}?`,
      message: 'This removes the saved per-device file copies and registry snapshots for this game. Its next launch will start from the PC’s current settings.',
      confirm: 'Clear saved copy',
    });
    if (!ok) return;
    clearing = deviceUuid;
    clearError = '';
    try {
      await api.gameSettings.clear(uuid, deviceUuid);
      reload += 1;
    } catch (error) {
      clearError = error instanceof Error ? error.message : String(error);
    } finally {
      clearing = '';
    }
  }

  /** The saved lists: the host's copies follow them, not unsaved edits. */
  const savedKey = $derived(
    JSON.stringify([draft.saved['game-settings-files'] ?? [], draft.saved['game-settings-registry'] ?? []]),
  );

  $effect(() => {
    const uuid = draft.saved.uuid;
    void savedKey;
    void reload;
    status = null;
    failure = '';
    const hasConfigured = untrack(
      () =>
        settingsFilePaths(draft.settingsFiles.map((row) => row.value)).length > 0 ||
        settingsRegistryKeys(draft.settingsRegistry.map((row) => row.value)).length > 0,
    );
    if (!uuid || !hasConfigured) return;
    let current = true;
    api.gameSettings
      .status(uuid)
      .then((value) => {
        if (current) status = value;
      })
      .catch((error: unknown) => {
        if (current) failure = error instanceof Error ? error.message : String(error);
      });
    return () => {
      current = false;
    };
  });

  function deviceState(savedFiles: string[], savedReg: string[], files: string[], reg: string[]): string {
    const total = files.length + reg.length;
    const saved = savedFiles.length + savedReg.length;
    if (!total) return '';
    if (saved === total) return 'Saved copy';
    if (!saved) return 'Not yet: its first launch keeps the current settings';
    const parts: string[] = [];
    if (files.length) parts.push(`${savedFiles.length} of ${files.length} files`);
    if (reg.length) parts.push(`${savedReg.length} of ${reg.length} registry keys`);
    return `Saved copy of ${parts.join(', ')}`;
  }
</script>

<div class="settings-files">
  <fieldset class="list" aria-describedby="{id}-hint">
    <legend>Game settings files</legend>
    <p class="hint" id="{id}-hint">
      Each device gets its own copy of these files, such as the game’s resolution and quality. The PC’s own files
      come back when the game closes. Use the full path; %LOCALAPPDATA%, %APPDATA%, %USERPROFILE% and other Windows
      variables work.
    </p>
    {#each draft.settingsFiles as row, index (row.key)}
      {@const error = settingsFileError(row.value)}
      <div class="item">
        <input
          class="input mono"
          aria-label="Game settings file {index + 1}"
          aria-invalid={error ? 'true' : undefined}
          autocomplete="off"
          spellcheck="false"
          placeholder="%LOCALAPPDATA%\Game\Saved\Config\GameUserSettings.ini"
          bind:value={row.value}
        />
        <button
          type="button"
          class="remove"
          title="Remove"
          aria-label="Remove game settings file {index + 1}"
          onclick={() => draft.settingsFiles.splice(index, 1)}
        >
          <Icon name="x" size={15} />
        </button>
      </div>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    {/each}
    {#if draft.settingsFilesError && !draft.settingsFiles.some((row) => settingsFileError(row.value))}
      <p class="error" role="alert">{draft.settingsFilesError}</p>
    {/if}
    <div>
      <Button size="sm" icon="plus" onclick={() => draft.settingsFiles.push(textRow())}>Add settings file</Button>
    </div>
  </fieldset>

  <fieldset class="list" aria-describedby="{id}-reg-hint">
    <legend>Registry keys</legend>
    <p class="hint" id="{id}-reg-hint">
      Each device gets its own snapshot of these Windows registry keys (for example Unity or older PC games that store
      resolution in the registry). The PC’s own values come back when the game closes. Use a key under
      HKCU\Software\Company\Game.
    </p>
    {#each draft.settingsRegistry as row, index (row.key)}
      {@const error = settingsRegistryError(row.value)}
      <div class="item">
        <input
          class="input mono"
          aria-label="Game settings registry key {index + 1}"
          aria-invalid={error ? 'true' : undefined}
          autocomplete="off"
          spellcheck="false"
          placeholder="HKCU\Software\Company\Game"
          bind:value={row.value}
        />
        <button
          type="button"
          class="remove"
          title="Remove"
          aria-label="Remove game settings registry key {index + 1}"
          onclick={() => draft.settingsRegistry.splice(index, 1)}
        >
          <Icon name="x" size={15} />
        </button>
      </div>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    {/each}
    {#if draft.settingsRegistryError && !draft.settingsRegistry.some((row) => settingsRegistryError(row.value))}
      <p class="error" role="alert">{draft.settingsRegistryError}</p>
    {/if}
    <div>
      <Button size="sm" icon="plus" onclick={() => draft.settingsRegistry.push(textRow())}>Add registry key</Button>
    </div>
    {#if detached}
      <p class="note">
        This app starts its game with detached commands, so the host may not see the game close: the PC’s settings
        come back when the stream ends, even if the game still runs. The last three PC backups are kept.
      </p>
    {/if}
  </fieldset>

  {#if failure}
    <p class="error" role="alert">Could not read the saved copies: {failure}</p>
  {:else if status && (status.files.length || (status.registry?.length ?? 0))}
    {@const regList = status.registry ?? []}
    {#each status.pending.filter((swap) => !swap.running && swap.error) as swap (swap.id)}
      <div class="stuck">
        <p class="error" role="alert">
          The settings are not back from {swap.deviceName || swap.device} yet: {swap.error}
        </p>
        <Button size="sm" disabled={releasing !== ''} onclick={() => release(swap.id)}>
          {releasing === swap.id ? 'Putting back…' : 'Put back now'}
        </Button>
      </div>
    {/each}
    {#if releaseError}<p class="error" role="alert">{releaseError}</p>{/if}
    {#if clearError}<p class="error" role="alert">{clearError}</p>{/if}
    {#if status.devices.length}
      <ul class="devices" aria-label="Saved copies by device">
        {#each status.devices as device (device.uuid)}
          {@const running = status.pending.some((swap) => swap.device === device.uuid && swap.running)}
          {@const savedReg = device.savedRegistry ?? []}
          {@const hasSaved = device.saved.length > 0 || savedReg.length > 0}
          <li>
            <span class="name">{device.name || device.uuid}</span>
            <span class="device-right">
              <span class="muted">{running ? 'In use now' : deviceState(device.saved, savedReg, status.files, regList)}</span>
              {#if hasSaved && !running}
                <Button
                  size="sm"
                  disabled={clearing !== ''}
                  onclick={() => clearDevice(device.uuid, device.name)}
                >
                  {clearing === device.uuid ? 'Clearing…' : 'Clear'}
                </Button>
              {/if}
            </span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">Pair a device to give it its own copy.</p>
    {/if}
  {/if}
</div>

<style>
  .settings-files {
    display: grid;
    gap: var(--space-4);
  }
  .list {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  legend {
    padding: 0;
    margin-bottom: var(--space-1);
    font-weight: var(--weight-medium);
    font-size: var(--text-sm);
  }
  .hint {
    font-size: var(--text-xs);
    color: var(--muted);
    line-height: 1.45;
  }
  .note {
    font-size: var(--text-xs);
    color: var(--warning, var(--muted));
    line-height: 1.45;
  }
  .stuck {
    display: grid;
    gap: var(--space-2);
    justify-items: start;
  }
  .error {
    font-size: var(--text-xs);
    color: var(--danger);
    line-height: 1.45;
  }
  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--space-2);
    align-items: center;
  }
  .remove {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: none;
    color: var(--muted);
    cursor: pointer;
  }
  .remove:hover {
    background: var(--danger-soft);
    color: var(--danger);
  }
  .devices {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .devices li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--text-sm);
  }
  .device-right {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .name {
    font-weight: var(--weight-medium);
  }
</style>
