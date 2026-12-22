// Game settings files swapped per device (the host's butterpollo_core::game_settings): whole
// files, each a path with a drive letter or a %NAME% first.

export const SETTINGS_FILES_KEY = 'game-settings-files';
export const MAX_SETTINGS_FILES = 16;
export const SETTINGS_REGISTRY_KEY = 'game-settings-registry';
export const MAX_SETTINGS_REGISTRY = 16;

/** The paths listed, trimmed, blanks dropped. */
export function settingsFilePaths(values: string[]): string[] {
  return values.map((value) => value.trim()).filter(Boolean);
}

/** The paths an app record lists. */
export function storedSettingsFiles(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === 'string') : [];
}

/** What is wrong with one path, or '': the host's own checks, so a save is not refused. */
export function settingsFileError(path: string): string {
  const value = path.trim();
  if (!value) return '';
  if (/[\u0000-\u001f]/.test(value) || value.length > 1024) return 'A path is one line of at most 1024 characters.';
  if ((value.split('%').length - 1) % 2) return 'Write environment variables as %NAME%.';
  if (!/^([A-Za-z]:[\\/]|%[A-Za-z0-9_()-]+%)/.test(value)) {
    return 'Start with a drive letter, such as C:\\, or a variable such as %LOCALAPPDATA%.';
  }
  if (value.slice(2).replace(/%[^%]*%/g, 'x').includes(':')) return 'A colon belongs only after the drive letter.';
  if (value.split(/[\\/]/).some((part) => part.trim() === '..')) return 'Name the file’s own folder, without “..”.';
  if (/[\\/]$/.test(value)) return 'Name the settings file, not its folder.';
  return '';
}

/** Why the list cannot be saved, or ''. */
export function settingsFilesError(values: string[]): string {
  const paths = settingsFilePaths(values);
  const wrong = paths.map(settingsFileError).find(Boolean);
  if (wrong) return wrong;
  if (paths.length > MAX_SETTINGS_FILES) return `At most ${MAX_SETTINGS_FILES} files.`;
  const seen = new Set<string>();
  for (const path of paths) {
    const normal = path.replaceAll('/', '\\').toLowerCase();
    if (seen.has(normal)) return `${path} is listed twice.`;
    seen.add(normal);
  }
  return '';
}

/** The registry keys listed, trimmed, blanks dropped. */
export function settingsRegistryKeys(values: string[]): string[] {
  return values.map((value) => value.trim()).filter(Boolean);
}

/** The registry keys an app record lists. */
export function storedSettingsRegistry(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === 'string') : [];
}

function stripWow6432Prefix(lowerSegs: string[]): string[] {
  let start = 0;
  while (start < lowerSegs.length && lowerSegs[start] === 'wow6432node') {
    start += 1;
  }
  return lowerSegs.slice(start);
}

function isSensitiveRegistrySubtree(effective: string[]): boolean {
  const first = effective[0];
  if (first === 'policies' || first === 'classes' || first === 'registeredapplications') {
    return true;
  }
  if (
    first === 'microsoft' &&
    (effective[1] === 'windows' ||
      effective[1] === 'windows nt' ||
      effective[1] === 'command processor' ||
      effective[1] === 'active setup')
  ) {
    return true;
  }
  return false;
}

/** Normalizes a valid registry key to `HKCU\Software\...`, or returns null if invalid. */
export function normalizeRegistryKey(raw: string): string | null {
  if (/[\r\n\u0000]/.test(raw)) return null;
  const value = raw.trim();
  if (!value || /[\u0000-\u001f]/.test(value) || value.length > 1024) return null;
  const slashed = value.replaceAll('/', '\\');
  if (slashed.endsWith('\\')) return null;
  const lower = slashed.toLowerCase();
  let afterHive = '';
  if (lower.startsWith('hkcu\\')) afterHive = slashed.slice(5);
  else if (lower.startsWith('hkey_current_user\\')) afterHive = slashed.slice(18);
  else return null;
  if (!afterHive.toLowerCase().startsWith('software\\')) return null;
  const rest = afterHive.slice(9);
  const segments = rest.split('\\');
  if (segments.some((part) => !part.trim() || part.trim() === '.' || part.trim() === '..')) return null;
  const effective = stripWow6432Prefix(segments.map((part) => part.trim().toLowerCase()));
  if (effective.length < 2) return null;
  if (isSensitiveRegistrySubtree(effective)) return null;
  return `HKCU\\Software\\${segments.join('\\')}`;
}

/** What is wrong with one registry key, or '': mirrors the host's own checks. */
export function settingsRegistryError(key: string): string {
  if (/[\r\n\u0000]/.test(key)) return 'A registry key is one line of at most 1024 characters.';
  const value = key.trim();
  if (!value) return '';
  if (/[\u0000-\u001f]/.test(value) || value.length > 1024) return 'A registry key is one line of at most 1024 characters.';
  const slashed = value.replaceAll('/', '\\');
  if (slashed.endsWith('\\')) return 'Remove the trailing backslash.';
  const lower = slashed.toLowerCase();
  let afterHive = '';
  if (lower.startsWith('hkcu\\')) afterHive = slashed.slice(5);
  else if (lower.startsWith('hkey_current_user\\')) afterHive = slashed.slice(18);
  else return 'Start with HKCU\\Software\\ or HKEY_CURRENT_USER\\Software\\.';
  if (!afterHive.toLowerCase().startsWith('software\\')) {
    return 'Only keys under HKCU\\Software\\<Company>\\<Game> are allowed.';
  }
  const segments = afterHive.slice(9).split('\\');
  if (segments.some((part) => !part.trim() || part.trim() === '.' || part.trim() === '..')) {
    return 'Empty, “.”, and “..” segments are not allowed.';
  }
  const effective = stripWow6432Prefix(segments.map((part) => part.trim().toLowerCase()));
  if (effective.length < 2) {
    return 'Use at least two segments under HKCU\\Software\\ (for example HKCU\\Software\\Company\\Game).';
  }
  if (isSensitiveRegistrySubtree(effective)) {
    return 'Sensitive Windows registry subtrees cannot be managed.';
  }
  return '';
}

/** Why the registry key list cannot be saved, or ''. */
export function settingsRegistriesError(values: string[]): string {
  const keys = settingsRegistryKeys(values);
  const wrong = keys.map(settingsRegistryError).find(Boolean);
  if (wrong) return wrong;
  if (keys.length > MAX_SETTINGS_REGISTRY) return `At most ${MAX_SETTINGS_REGISTRY} registry keys.`;
  const normalized: string[] = [];
  for (const key of keys) {
    const canonical = (normalizeRegistryKey(key) ?? key).toLowerCase();
    if (normalized.includes(canonical)) return `${key} is listed twice.`;
    if (normalized.some((other) => canonical.startsWith(`${other}\\`) || other.startsWith(`${canonical}\\`))) {
      return `${key} overlaps another listed registry key.`;
    }
    normalized.push(canonical);
  }
  return '';
}
