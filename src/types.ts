export type ProjectKind = 'flutter' | 'ios' | 'android' | 'reactNative';
export type Platform = 'android' | 'ios';
export type Host = 'macos' | 'linux' | 'windows';
export type BuildStatus = 'running' | 'succeeded' | 'failed' | 'cancelled' | 'interrupted';

export interface Notes {
  tr: string;
  en: string;
}

export interface BuildLine {
  kind: 'command' | 'stdout' | 'stderr' | 'system';
  text: string;
  at: number;
}

export interface BuildRecord {
  id: string;
  projectId: string;
  targetId: string;
  label: string;
  startedAt: number;
  finishedAt: number | null;
  status: BuildStatus;
  lines: BuildLine[];
  exitCode: number | null;
  releaseKey?: string | null;
}

export interface BuildNotification {
  record: BuildRecord;
  line: BuildLine | null;
}

export interface ProjectRecord {
  id: string;
  path: string;
  name: string;
  kind: ProjectKind;
  checklist: Record<string, string[]>;
  notes: Record<string, Notes>;
  history: BuildRecord[];
  preparation: BuildPreparation;
}

export interface Workspace {
  projects: ProjectRecord[];
  activeProjectId: string | null;
  host: Host;
}

export interface VersionSource {
  path: string;
  label: string;
  version: string | null;
  buildNumber: string | null;
  editable: boolean;
}

export interface Artifact {
  path: string;
  label: string;
  platform: Platform;
  modifiedAt: number;
  sizeBytes: number | null;
}

export interface Snapshot {
  kind: ProjectKind;
  name: string;
  path: string;
  platforms: Platform[];
  versionSources: VersionSource[];
  artifacts: Artifact[];
  warnings: string[];
  applicationIds?: { platform: Platform; id: string }[];
  expoManaged?: boolean;
  xcodeProjects: { path: string; schemes: string[] }[];
}

export interface BuildTarget {
  id: string;
  label: string;
  description: string;
  platform: Platform | null;
  enabled: boolean;
  reason: string | null;
  schemes: string[];
  defaultScheme: string | null;
  modules?: string[];
  defaultModule?: string | null;
  commandHint?: string | null;
  supportsPodInstall?: boolean;
  requiresSimulator?: boolean;
}

export interface BuildPreparation {
  clean: boolean;
  pubGet: boolean;
  podInstall: boolean;
}

export interface BuildOptions {
  scheme?: string;
  module?: string;
  variant?: string;
  clean?: boolean;
  exportOptionsPath?: string;
  pubGet?: boolean;
  podInstall?: boolean;
  simulator?: string;
}

export interface ProjectDetails {
  snapshot: Snapshot;
  git: {
    branch: string | null;
    dirtyCount: number;
    lastTag: string | null;
  };
  targets: BuildTarget[];
  checks: { label: string; detail: string; available: boolean }[];
}

export interface VersionPreview {
  version: string;
  buildNumber: string | null;
  changes: { path: string; before: string; after: string }[];
}

export interface CommitPreview {
  files: string[];
  message: string;
  stamp: string;
}

export type ReleaseApp = 'xcode' | 'transporter' | 'transporterStore';

export interface ReleaseApi {
  workspace(): Promise<Workspace>;
  pickFolder(): Promise<string | null>;
  pickExportOptions(): Promise<string | null>;
  addProject(path: string): Promise<Workspace>;
  selectProject(projectId: string): Promise<Workspace>;
  removeProject(projectId: string): Promise<Workspace>;
  projectDetails(projectId: string): Promise<ProjectDetails>;
  previewVersion(projectId: string, version: string, buildNumber: string | null): Promise<VersionPreview>;
  applyVersion(projectId: string): Promise<ProjectDetails>;
  saveChecklist(projectId: string, releaseKey: string, completed: string[]): Promise<void>;
  completedSteps(projectId: string, releaseKey: string): Promise<string[]>;
  setChecklistStep(projectId: string, releaseKey: string, step: string, done: boolean): Promise<string[]>;
  confirmResetChecklist(): Promise<boolean>;
  savePreparation(projectId: string, preparation: BuildPreparation): Promise<void>;
  saveNotes(projectId: string, releaseKey: string, notes: Notes): Promise<void>;
  generateNotes(projectId: string): Promise<Notes>;
  confirmReplaceNotes(): Promise<boolean>;
  startBuild(projectId: string, targetId: string, options: BuildOptions): Promise<BuildRecord>;
  cancelBuild(buildId: string): Promise<void>;
  activeBuild(): Promise<BuildRecord | null>;
  listenBuild(handler: (notification: BuildNotification) => void): Promise<() => void>;
  openArtifact(projectId: string, path: string): Promise<void>;
  revealArtifact(projectId: string, path: string): Promise<void>;
  openStore(platform: Platform): Promise<void>;
  createTag(projectId: string, tag: string): Promise<void>;
  previewReleaseCommit(projectId: string): Promise<CommitPreview>;
  startReleaseCommit(projectId: string, stamp: string, tag: string): Promise<BuildRecord>;
  openReleaseApp(application: ReleaseApp): Promise<void>;
  copyText(text: string): Promise<void>;
}
