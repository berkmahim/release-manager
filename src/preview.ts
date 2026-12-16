import { copyText } from './api';
import { releaseIdentity } from './presentation';
import type { BuildNotification, BuildRecord, BuildTarget, Notes, ProjectDetails, ProjectKind, ProjectRecord, ReleaseApi, VersionPreview, Workspace } from './types';

const fixturesEnabled = import.meta.env.DEV && new URLSearchParams(location.search).get('preview') === '1';
const makeProject = (id: string, name: string, kind: ProjectKind): ProjectRecord => ({
  id,
  name,
  kind,
  path: `/Users/deniz/Projects/${id}`,
  checklist: {},
  notes: {},
  history: [],
  preparation: { clean: false, pubGet: true, podInstall: false },
});

const rover = makeProject('rover-mobile', 'Rover Mobile', 'flutter');
const day = 86_400_000;
const now = Date.now();
rover.checklist['2.8.1+47'] = ['prep_git', 'prep_analyze', 'prep_test', 'ver_bump'];
rover.history = [{
  id: 'preview-aab',
  projectId: rover.id,
  targetId: 'android-aab',
  label: 'Android App Bundle',
  startedAt: now - day,
  finishedAt: now - day + 65437,
  status: 'succeeded',
  lines: [{ kind: 'stdout', text: '✓ build/app/outputs/bundle/release/app-release.aab', at: now - day + 65437 }],
  exitCode: 0,
}];

let model: Workspace = {
  host: 'macos',
  projects: fixturesEnabled ? [
    rover,
    makeProject('forma-ios', 'Forma iOS', 'ios'),
    makeProject('kinetix-android', 'Kinetix Android', 'android'),
    makeProject('orbit-app', 'Orbit App', 'reactNative'),
  ] : [],
  activeProjectId: fixturesEnabled ? rover.id : null,
};

const versions = new Map<string, { version: string; buildNumber: string | null }>();
const previews = new Map<string, VersionPreview>();
const listeners = new Set<(notification: BuildNotification) => void>();
let current: BuildRecord | null = null;
const copy = <T,>(value: T): T => structuredClone(value);

function projectFor(id: string) {
  const project = model.projects.find((item) => item.id === id);
  if (!project) throw new Error('Proje bulunamadı.');
  return project;
}

function details(projectId: string): ProjectDetails {
  const { id, name, kind, path } = projectFor(projectId);
  const android = kind !== 'ios';
  const ios = kind !== 'android';
  const ver = versions.get(id) ?? { version: '2.8.1', buildNumber: '47' };
  const targets: BuildTarget[] = [];
  if (android) {
    for (const [id, label, description] of [
      ['android-aab', 'Android App Bundle', 'Google Play için imzalı .aab paketi'],
      ['android-apk', 'Android APK', 'Cihaza yüklenebilir .apk paketi'],
    ]) {
      targets.push({
        id, label, description, platform: 'android', enabled: true, reason: null,
        schemes: [], defaultScheme: null, modules: kind === 'flutter' ? [] : [':app'], defaultModule: ':app',
      });
    }
  }
  if (ios) targets.push({
    id: kind === 'flutter' ? 'ios-ipa' : 'ios-archive', label: kind === 'flutter' ? 'iOS IPA' : 'iOS Archive', description: 'App Store Connect için iOS paketi',
    platform: 'ios', enabled: true, reason: null, schemes: kind === 'flutter' ? [] : [name], defaultScheme: kind === 'flutter' ? null : name, supportsPodInstall: kind === 'flutter' || kind === 'reactNative',
  });
  const utility = (id: string, label: string, commandHint: string) => {
    targets.push({ id, label, description: 'Projenin yerel komutunu çalıştır', commandHint, platform: null, enabled: true, reason: null, schemes: [], defaultScheme: null });
  };
  if (android && ios) utility('both-release', 'Android + iOS', 'Flutter AAB ve iOS IPA');
  utility('git-status', 'Git Durumu', 'git status --short --branch && git branch --list');
  utility('test', kind === 'flutter' ? 'Flutter Test' : 'Proje testleri', kind === 'flutter' ? 'flutter test' : 'npm run test');
  if (kind === 'flutter') {
    utility('analyze', 'Flutter Analyze', 'flutter analyze');
    utility('dependencies', 'Flutter Pub Get', 'flutter pub get');
    utility('clean', 'Flutter Clean', 'flutter clean && flutter pub get');
  }
  if (ios && kind !== 'ios') utility('pod-install', 'CocoaPods Install', 'pod install');
  return {
    snapshot: {
      name,
      path,
      kind,
      platforms: [...(android ? ['android' as const] : []), ...(ios ? ['ios' as const] : [])],
      warnings: [],
      applicationIds: [
        ...(android ? [{ platform: 'android' as const, id: 'com.example.rover' }] : []),
        ...(ios ? [{ platform: 'ios' as const, id: 'com.example.rover' }] : []),
      ],
      xcodeProjects: ios ? [{ path: 'ios/Rover.xcodeproj', schemes: ['Rover'] }] : [],
      versionSources: [
        { label: kind === 'flutter' ? 'Flutter manifesti' : 'Proje sürümü', path: kind === 'flutter' ? 'pubspec.yaml' : kind === 'ios' ? 'Forma.xcodeproj/project.pbxproj' : kind === 'android' ? 'app/build.gradle.kts' : 'package.json', ...ver, editable: true },
        ...(kind === 'flutter' ? [{
          label: 'Android yerel yapılandırması', path: 'android/local.properties', ...ver, editable: true,
        }] : []),
      ],
      artifacts: id === rover.id ? [
        {
          path: `${path}/build/app/outputs/bundle/release/app-release.aab`,
          label: 'app-release.aab', platform: 'android', modifiedAt: now - day, sizeBytes: 48_274_980,
        },
        {
          path: `${path}/build/ios/archive/Runner.xcarchive`,
          label: 'Runner.xcarchive', platform: 'ios', modifiedAt: now - 2 * day, sizeBytes: null,
        },
      ] : [],
    },
    git: { branch: id === rover.id ? 'main' : 'develop', dirtyCount: 0, lastTag: 'v2.8.0+46' },
    targets,
    checks: [
      { label: 'Git', detail: 'Komut satırında kullanılabilir', available: true },
      { label: kind === 'flutter' ? 'Flutter' : kind === 'ios' ? 'Xcode' : 'Java', detail: 'Komut satırında kullanılabilir', available: true },
    ],
  };
}

function broadcast(record: BuildRecord, line: BuildRecord['lines'][number] | null = null) {
  listeners.forEach((listener) => listener({ record: copy(line ? { ...record, lines: [] } : record), line }));
}

function finish(record: BuildRecord, status: 'succeeded' | 'cancelled') {
  if (current?.id !== record.id) return;
  current = null;
  record.status = status;
  record.finishedAt = Date.now();
  record.exitCode = status === 'succeeded' ? 0 : null;
  const project = projectFor(record.projectId);
  project.history.unshift(record);
  if (status === 'succeeded' && record.releaseKey) {
    const step: Record<string, string[]> = {
      analyze: ['prep_analyze'], test: ['prep_test'], 'android-aab': ['android_build'], 'ios-ipa': ['ios_build'],
      'ios-archive': ['ios_build'], 'both-release': ['android_build', 'ios_build'], 'release-commit': ['git_tag'],
    };
    project.checklist[record.releaseKey] = [...new Set([...(project.checklist[record.releaseKey] ?? []), ...(step[record.targetId] ?? [])])];
  }
  broadcast(record);
}

function startPreviewJob(projectId: string, targetId: string, label: string, commands: string[]) {
  if (current) throw new Error('Bir derleme zaten çalışıyor.');
  const startedAt = Date.now();
  const record: BuildRecord = {
    id: String(startedAt), projectId, targetId, label, startedAt,
    releaseKey: releaseIdentity(details(projectId).snapshot).key,
    status: 'running', lines: [], finishedAt: null, exitCode: null,
  };
  current = record;
  commands.forEach((command, index) => setTimeout(() => {
    if (current?.id !== record.id) return;
    const line = { kind: 'command' as const, text: `$ ${command}`, at: Date.now() };
    record.lines.push(line);
    broadcast(record, line);
  }, 200 + index * 400));
  setTimeout(() => finish(record, 'succeeded'), 1000 + commands.length * 400);
  return copy(record);
}

export const previewApi: ReleaseApi = {
  workspace: async () => copy(model),
  pickFolder: async () => {
    if (!fixturesEnabled) throw new Error('Yerel proje klasörlerini açmak için Release Manager masaüstü uygulamasını kullanın.');
    return '/Users/deniz/Projects/atlas-mobile';
  },
  pickExportOptions: async () => '/Users/deniz/Projects/ExportOptions.plist',
  addProject: async (path) => {
    const id = path.split('/').at(-1) ?? 'atlas-mobile';
    if (!model.projects.some((project) => project.id === id)) {
      model.projects.push({ ...makeProject(id, 'Atlas Mobile', 'reactNative'), path });
    }
    model.activeProjectId = id;
    return copy(model);
  },
  selectProject: async (id) => {
    projectFor(id);
    model.activeProjectId = id;
    return copy(model);
  },
  removeProject: async (id) => {
    model = { ...model, projects: model.projects.filter((project) => project.id !== id) };
    if (model.activeProjectId === id) model.activeProjectId = model.projects[0]?.id ?? null;
    return copy(model);
  },
  projectDetails: async (id) => details(id),
  previewVersion: async (id, version, buildNumber) => {
    if (!/^\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(version)) throw new Error('Sürümü X.Y.Z biçiminde yazın.');
    const value = (newVersion: string, newBuild: string | null) => [newVersion, newBuild].filter(Boolean).join('+');
    const changed = details(id).snapshot.versionSources.filter((item) => item.version !== version || (buildNumber !== null && item.buildNumber !== buildNumber));
    const preview = {
      version, buildNumber, changes: changed.map((item) => ({
        path: item.path, before: value(item.version ?? '', item.buildNumber), after: value(version, buildNumber ?? item.buildNumber),
      })),
    };
    previews.set(id, preview);
    return copy(preview);
  },
  applyVersion: async (id) => {
    const preview = previews.get(id);
    if (!preview) throw new Error('Önce sürüm değişikliklerinin önizlemesini açın.');
    versions.set(id, { version: preview.version, buildNumber: preview.buildNumber ?? details(id).snapshot.versionSources[0].buildNumber });
    previews.delete(id);
    const next = details(id);
    const key = releaseIdentity(next.snapshot).key;
    projectFor(id).checklist[key] = [...new Set([...(projectFor(id).checklist[key] ?? []), 'ver_bump'])];
    return next;
  },
  saveChecklist: async (id, releaseKey, completed) => {
    projectFor(id).checklist[releaseKey] = completed;
  },
  completedSteps: async (id, releaseKey) => copy(projectFor(id).checklist[releaseKey] ?? []),
  setChecklistStep: async (id, releaseKey, step, done) => {
    const project = projectFor(id);
    const completed = new Set(project.checklist[releaseKey] ?? []);
    if (done) completed.add(step);
    else completed.delete(step);
    project.checklist[releaseKey] = [...completed];
    return copy(project.checklist[releaseKey]);
  },
  confirmResetChecklist: async () => window.confirm('Bu sürümün tamamlanan rehber adımları sıfırlansın mı?'),
  savePreparation: async (id, preparation) => { projectFor(id).preparation = preparation; },
  saveNotes: async (id, releaseKey, notes: Notes) => {
    projectFor(id).notes[releaseKey] = notes;
  },
  generateNotes: async () => ({
    tr: '- Ayarlarda hesap geçişi kolaylaştırıldı.\n- Çevrimdışı senkronizasyon iyileştirildi.',
    en: '- Simplified account switching in Settings.\n- Improved offline synchronization.',
  }),
  confirmReplaceNotes: async () => window.confirm('Git commit’lerinden oluşturulan metin mevcut taslağın yerini alacak. Devam edilsin mi?'),
  startBuild: async (projectId, targetId, options) => {
    const target = details(projectId).targets.find((item) => item.id === targetId);
    if (!target) throw new Error('Derleme hedefi bulunamadı.');
    let commands = [target.commandHint ?? target.label];
    if (projectFor(projectId).kind === 'flutter') {
      const android = targetId === 'android-aab' || targetId === 'android-apk' || targetId === 'both-release';
      const ios = targetId === 'ios-ipa' || targetId === 'both-release';
      if (android || ios) commands = [
        ...(options.clean ? ['flutter clean'] : []),
        ...(options.clean || options.pubGet !== false ? ['flutter pub get'] : []),
        ...(android ? [`flutter build ${targetId === 'android-apk' ? 'apk' : 'appbundle'} --release --no-pub`] : []),
        ...(ios && options.podInstall ? ['pod install'] : []),
        ...(ios ? ['flutter build ipa --release --no-pub'] : []),
      ];
    }
    return startPreviewJob(projectId, targetId, target.label, commands);
  },
  cancelBuild: async (id) => {
    if (current?.id === id) finish(current, 'cancelled');
  },
  activeBuild: async () => copy(current),
  listenBuild: async (handler) => {
    listeners.add(handler);
    return () => listeners.delete(handler);
  },
  openArtifact: async () => { throw new Error('Çıktı dosyaları masaüstü uygulamasında açılabilir.'); },
  revealArtifact: async () => { throw new Error('Çıktı klasörleri masaüstü uygulamasında açılabilir.'); },
  openStore: async (platform) => { window.open(platform === 'ios' ? 'https://appstoreconnect.apple.com/' : 'https://play.google.com/console/', '_blank', 'noopener,noreferrer'); },
  createTag: async () => undefined,
  previewReleaseCommit: async (id) => {
    const { snapshot } = details(id);
    return { files: snapshot.versionSources.filter(({ editable }) => editable).map(({ path }) => path), message: `release: v${releaseIdentity(snapshot).key}`, stamp: id };
  },
  startReleaseCommit: async (id, stamp, tag) => {
    if (stamp !== id) throw new Error('Önizleme geçersiz.');
    return startPreviewJob(id, 'release-commit', 'Sürüm commit’i ve Git etiketi', ['git commit --only', `git tag ${tag}`]);
  },
  openReleaseApp: async (application) => {
    if (application === 'transporterStore') {
      window.open('https://apps.apple.com/tr/app/transporter/id1450874784', '_blank', 'noopener,noreferrer');
    } else {
      throw new Error('Masaüstü uygulamasında açılabilir.');
    }
  },
  copyText,
};
