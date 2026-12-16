import { Box, CodeXml, Command, Layers3, Smartphone } from 'lucide-react';
import type { Artifact, BuildStatus, Host, ProjectKind, Snapshot, VersionSource } from './types';

export const projectKinds = {
  flutter: { label: 'Flutter', icon: Layers3, color: 'blue' },
  ios: { label: 'Native iOS', icon: Command, color: 'lilac' },
  android: { label: 'Native Android', icon: Smartphone, color: 'green' },
  reactNative: { label: 'React Native', icon: CodeXml, color: 'cyan' },
} satisfies Record<ProjectKind, { label: string; icon: typeof Box; color: string }>;

export const hostNames: Record<Host, string> = { macos: 'macOS', linux: 'Linux', windows: 'Windows' };

export const buildStatus: Record<BuildStatus, { text: string; color: string }> = {
  running: { text: 'Çalışıyor', color: 'blue' },
  succeeded: { text: 'Başarılı', color: 'green' },
  failed: { text: 'Başarısız', color: 'red' },
  cancelled: { text: 'İptal edildi', color: 'neutral' },
  interrupted: { text: 'Yarıda kesildi', color: 'amber' },
};

export function primarySource(snapshot: Snapshot): VersionSource | undefined {
  return snapshot.versionSources.find((source) => source.editable && source.version)
    ?? snapshot.versionSources.find((source) => snapshot.expoManaged && source.path === 'app.json' && source.version)
    ?? snapshot.versionSources.find((source) => source.version)
    ?? snapshot.versionSources.find((source) => source.buildNumber);
}

export function releaseIdentity(snapshot: Snapshot) {
  const primary = primarySource(snapshot);
  const version = primary?.version ?? null;
  const buildNumber = primary?.buildNumber ?? null;
  return { version, buildNumber, key: version ? [version, buildNumber].filter(Boolean).join('+') : 'unversioned' };
}

export function platformName(platform: 'ios' | 'android') {
  return platform === 'ios' ? 'iOS' : 'Android';
}

const dateFormat = new Intl.DateTimeFormat('tr-TR', {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
});

const timeFormat = new Intl.DateTimeFormat('tr-TR', {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
});

export function formatDate(value: number) {
  return value ? dateFormat.format(value) : '—';
}

export function formatTime(value: number) {
  return timeFormat.format(value);
}

export function formatElapsed(start: number, end: number) {
  const total = Math.max(0, Math.floor((end - start) / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor(total / 60) % 60;
  const seconds = String(total % 60).padStart(2, '0');
  return hours ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
}

export function artifactSize({ sizeBytes }: Artifact) {
  if (sizeBytes === null) return 'Klasör';
  if (sizeBytes < 1024) return `${sizeBytes} B`;
  if (sizeBytes < 1024 ** 2) return `${(sizeBytes / 1024).toFixed(1)} KB`;
  return `${(sizeBytes / 1024 ** 2).toFixed(1)} MB`;
}

export function abbreviatedPath(path: string) {
  return path.replace(/^(?:\/Users\/|\/home\/|[a-z]:\\Users\\)[^/\\]+/i, '~');
}

export function filename(path: string) {
  return path.split(/[/\\]/).filter(Boolean).at(-1) ?? path;
}

export function errorMessage(error: unknown) {
  return typeof error === 'string' ? error : error instanceof Error ? error.message : 'İşlem tamamlanamadı.';
}

export function isReleaseTarget(id: string) {
  return ['android-aab', 'android-apk', 'ios-ipa', 'ios-archive', 'both-release'].includes(id);
}
