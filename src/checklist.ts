import { releaseIdentity } from './presentation';
import type { Artifact, BuildTarget, Host, Platform, ProjectDetails } from './types';

export type GuideAction =
  | { kind: 'target'; targetId: string }
  | { kind: 'openStore'; platform: Platform }
  | { kind: 'revealArtifact' | 'openArtifact'; path: string }
  | { kind: 'versions' | 'notes' | 'commitTag' | 'transporter' | 'xcode' | 'transporterStore' | 'outputs' };

interface StepAction {
  label: string;
  action: GuideAction;
  reason?: string;
}

export const guidePhases = [
  { id: 'preparation', number: 1, title: 'Hazırlık ve kod kontrolü', color: 'blue' },
  { id: 'version', number: 2, title: 'Sürüm ve dosya güncelleme', color: 'teal' },
  { id: 'android', number: 3, title: 'Android ve Google Play', color: 'green' },
  { id: 'ios', number: 4, title: 'iOS ve App Store Connect', color: 'lilac' },
  { id: 'archive', number: 5, title: 'Git etiketi ve arşivleme', color: 'amber' },
] as const;

export interface GuideStep {
  id: string;
  phase: typeof guidePhases[number]['id'];
  number: number;
  title: string;
  summary: string;
  details: string[];
  command?: string;
  actions: StepAction[];
}

function targetAction(
  targets: BuildTarget[],
  targetId: string,
  label: string,
  unavailable: string,
): StepAction {
  const target = targets.find(({ id }) => id === targetId);
  return {
    label,
    action: { kind: 'target', targetId },
    reason: target?.enabled ? undefined : target?.reason || unavailable,
  };
}

function latestArtifact(artifacts: Artifact[], extension: string) {
  return artifacts
    .filter(({ path }) => path.toLowerCase().endsWith(extension))
    .sort((a, b) => b.modifiedAt - a.modifiedAt)[0];
}

function outputAction(artifact: Artifact | undefined, label: string): StepAction {
  return artifact
    ? { label, action: { kind: 'revealArtifact', path: artifact.path } }
    : { label: 'Derleme çıktılarını göster', action: { kind: 'outputs' } };
}

function gradleCommand(target: BuildTarget | undefined, task: string, host?: Host, nested?: boolean) {
  const module = target?.defaultModule;
  if (module && !/^:[A-Za-z0-9_:-]+$/.test(module)) return undefined;
  const command = host === 'windows' ? '.\\gradlew.bat' : './gradlew';
  const prefix = nested ? (host === 'windows' ? 'Set-Location android\n' : 'cd android && ') : '';
  return `${prefix}${command} ${module ?? ''}:${task}`;
}

function shellQuote(path: string) {
  return `'${path.replaceAll("'", "'\\''")}'`;
}

function detectedOutput(artifact: Artifact | undefined, root: string, fallback: string) {
  if (!artifact) return fallback;
  const path = artifact.path;
  const normalizedRoot = root.replaceAll('\\', '/').replace(/\/$/, '');
  const normalizedPath = path.replaceAll('\\', '/');
  return normalizedPath.startsWith(`${normalizedRoot}/`)
    ? normalizedPath.slice(normalizedRoot.length + 1)
    : path;
}

export function checklistSteps(details: ProjectDetails, host?: Host): GuideStep[] {
  const { snapshot, git, targets, checks } = details;
  const flutter = snapshot.kind === 'flutter';
  const reactNative = snapshot.kind === 'reactNative';
  const hasAndroid = snapshot.platforms.includes('android');
  const hasIos = snapshot.platforms.includes('ios');
  const { version, buildNumber, key } = releaseIdentity(snapshot);
  const releaseTitle = version ? [version, buildNumber].filter(Boolean).join('+') : 'X.Y.Z+N';
  const aab = latestArtifact(snapshot.artifacts, '.aab');
  const ipa = latestArtifact(snapshot.artifacts, '.ipa');
  const archive = latestArtifact(snapshot.artifacts, '.xcarchive');
  const findTarget = (id: string) => targets.find((target) => target.id === id);
  const hasGitRepository = Boolean(git.branch);
  const gitReason = hasGitRepository ? undefined : 'Proje klasöründe bir Git deposu algılanmadı.';
  const xcodeReason = host && host !== 'macos'
    ? 'Xcode Organizer ve Transporter macOS üzerinde açılır.'
    : checks.find(({ label, available }) => label === 'Xcode' && !available)?.detail;
  const transporterReason = host && host !== 'macos' ? 'Transporter macOS üzerinde açılır.' : undefined;
  const iosTargetId = flutter ? 'ios-ipa' : 'ios-archive';
  const iosTarget = findTarget(iosTargetId);
  const availableFrom = (ids: string[]) => ids.map(findTarget).find((target) => target?.enabled)
    ?? ids.map(findTarget).find(Boolean);
  const analysis = availableFrom(flutter ? ['analyze'] : ['lint', 'android-lint', 'ios-analyze']);
  const tests = availableFrom(['test', 'android-test', 'ios-test']);
  const notesAction: StepAction = { label: 'Sürüm notlarını aç', action: { kind: 'notes' } };
  const appStoreAction: StepAction = { label: 'App Store Connect’i aç', action: { kind: 'openStore', platform: 'ios' } };
  const iosId = snapshot.applicationIds?.find(({ platform }) => platform === 'ios')?.id;
  const iosScheme = iosTarget?.defaultScheme;
  const fileLabel = snapshot.versionSources.find((source) => source.editable)?.path;
  const versionCommand = key !== 'unversioned' && /^[0-9A-Za-z][0-9A-Za-z.+_-]*$/.test(key) ? `v${key}` : 'vX.Y.Z+N';
  const gitVersionSource = fileLabel && /^[0-9A-Za-z._/-]+$/.test(fileLabel) ? fileLabel : null;
  const gitCommitHint = gitVersionSource
    ? `git --literal-pathspecs commit --only -m "release: ${versionCommand}" -- "${gitVersionSource}" && git tag "${versionCommand}"`
    : `git tag "${versionCommand}"`;

  const steps: GuideStep[] = [
    {
      id: 'prep_git', phase: 'preparation', number: 1,
      title: 'Git dalını ve değişiklikleri kontrol et',
      summary: 'Yayınlayacağın dalı ve çalışma ağacındaki yerel değişiklikleri doğrula.',
      details: [
        git.branch
          ? `Aktif dal ${git.branch} · ${git.dirtyCount === 0 ? 'Çalışma ağacı temiz' : `${git.dirtyCount} yerel değişiklik`}.`
          : 'Çalışma alanında Git dalı bilgisi bulunamadı.',
        'Yayına çıkacak değişikliklerin ana dala veya yayın dalına birleştirildiğini doğrula.',
      ],
      command: findTarget('git-status')?.commandHint?.replace(' → ', ' && ') ?? 'git status --short --branch',
      actions: [targetAction(targets, 'git-status', 'Git durumunu göster', gitReason ?? 'Git komutu algılanmadı.')],
    },
    {
      id: 'prep_analyze', phase: 'preparation', number: 2,
      title: flutter ? 'Kod analizini çalıştır (flutter analyze)' : 'Kod analizini çalıştır',
      summary: 'Derleme öncesi statik analiz hatalarını ve uyarıları gözden geçir.',
      details: [
        flutter ? 'Dart analiz aracı, proje kaynaklarını tarar ve sonuçları derleme günlüğünde gösterir.'
          : 'Projenin kullandığı statik analiz veya lint aracını çalıştır ve çıkan sorunları gözden geçir.',
      ],
      command: analysis?.commandHint ?? (flutter ? 'flutter analyze' : undefined),
      actions: [targetAction(targets, analysis?.id ?? 'analyze', 'Analizi çalıştır', 'Bu proje için bir analiz komutu algılanmadı.')],
    },
    {
      id: 'prep_test', phase: 'preparation', number: 3,
      title: flutter ? 'Otomatik testleri çalıştır (flutter test)' : 'Otomatik testleri çalıştır',
      summary: 'Yayınlanacak sürüm için mevcut otomatik testlerin geçtiğini doğrula.',
      details: [
        flutter ? 'test/ klasöründeki birim ve widget testleri çalıştırılır.'
          : reactNative ? 'package.json dosyasındaki test betiğinin sonuçlarını gözden geçir.'
          : hasAndroid ? 'Release varyantının Gradle birim testlerini çalıştır.'
          : 'Xcode’da yayın scheme’ine bağlı test hedeflerini çalıştır ve sonuçları gözden geçir.',
      ],
      command: tests?.commandHint ?? (flutter ? 'flutter test' : undefined),
      actions: [targetAction(targets, tests?.id ?? 'test', 'Testleri çalıştır', 'Bu proje için bir test hedefi algılanmadı.')],
    },
    {
      id: 'ver_bump', phase: 'version', number: 4,
      title: 'Sürümü ve yapı numarasını güncelle',
      summary: 'Yeni sürümü gir, dosya değişikliklerini önizle ve projeye uygula.',
      details: [
        version ? `Mevcut sürüm ${releaseTitle}.` : 'Mevcut uygulama sürümü tespit edilemedi.',
        ...(hasAndroid ? ['Google Play’in kabul ettiği son versionCode değerinden büyük bir yapı numarası kullan.'] : []),
        ...(hasIos ? ['App Store Connect’te yayın sürümünü ve ilgili sürümün son CFBundleVersion değerini kontrol et.'] : []),
        flutter ? 'pubspec.yaml içindeki version alanı kaynak değerdir. Flutter, Gradle ve Xcode için kullanılan sürüm değerlerini derleme sırasında üretir.'
          : snapshot.expoManaged ? 'Expo uygulama sürümünü app.json veya Expo yapılandırmasında, EAS yapı numaralarını Expo üzerinden güncelle.'
          : 'Gradle veya Xcode kaynaklarındaki sürüm değerlerini karşılaştır. Proje bir değişken kullanıyorsa değişkenin tanımını güncelle.',
      ],
      command: flutter ? 'flutter pub get' : undefined,
      actions: [
        { label: 'Sürüm sekmesine git', action: { kind: 'versions' } },
        ...(flutter ? [targetAction(targets, 'dependencies', 'Flutter Pub Get çalıştır', 'Flutter bağımlılık komutu algılanmadı.')] : []),
      ],
    },
  ];

  if (hasAndroid) {
    steps.push(
      {
        id: 'android_build', phase: 'android', number: 5,
        title: 'Android App Bundle (.aab) oluştur',
        summary: 'Google Play’e yüklemek için imzalı release AAB paketi üret.',
        details: [
          'Projenin release imzalama yapılandırmasını ve seçili keystore’u doğrula.',
          snapshot.expoManaged ? 'Bu Expo projesinde AAB paketini EAS Build üzerinden oluştur.'
            : `AAB çıktısı ${detectedOutput(aab, snapshot.path, flutter ? 'build/app/outputs/bundle/release/app-release.aab' : 'uygulama modülünün build/outputs/bundle klasörü')}.`,
        ],
        command: flutter ? 'flutter build appbundle --release' : snapshot.expoManaged ? undefined : gradleCommand(findTarget('android-aab'), 'bundleRelease', host, reactNative),
        actions: [targetAction(targets, 'android-aab', 'Android AAB derle', 'Bu projede yerel Android AAB hedefi kullanılamıyor.')],
      },
      {
        id: 'android_upload', phase: 'android', number: 6,
        title: 'Google Play Console’a yükle ve yayınla',
        summary: 'AAB paketini Play Console’da seçtiğin yayın kanalına yükle.',
        details: [
          `Play Console’da ${snapshot.name} uygulamasını aç, üretim veya dahili test kanalından yeni sürüm oluştur.`,
          'AAB paketini yükle. Sürüm Notları sekmesindeki Türkçe ve İngilizce metinleri ilgili alanlara ekle.',
          'Sürümü gözden geçir ve incelemeye gönder.',
        ],
        actions: [
          { label: 'Play Console’u aç', action: { kind: 'openStore', platform: 'android' } },
          outputAction(aab, 'AAB dosyasını göster'),
          notesAction,
        ],
      },
    );
  }

  if (hasIos) {
    steps.push(
      {
        id: 'ios_build', phase: 'ios', number: 7,
        title: flutter ? 'iOS IPA ve Xcode Archive oluştur' : 'Xcode arşivi ve IPA oluştur',
        summary: 'App Store Connect ve TestFlight için bir release arşivi ve gerekiyorsa IPA üret.',
        details: [
          iosId ? `Bundle ID ${iosId}. Xcode’da yayına ait Team ve imzalama ayarlarını kontrol et.`
            : 'Xcode’da yayına ait Team, Bundle ID ve imzalama ayarlarını kontrol et.',
          snapshot.expoManaged ? 'Bu Expo projesinde iOS paketini EAS Build üzerinden oluştur.'
            : `Arşiv çıktısı ${detectedOutput(archive, snapshot.path, flutter ? 'build/ios/archive/Runner.xcarchive' : 'Xcode arşivi (.xcarchive)')}.`,
          ...(flutter || ipa ? [`IPA çıktısı ${detectedOutput(ipa, snapshot.path, 'build/ios/ipa klasörü')}.`]
            : snapshot.expoManaged ? [] : ['IPA dışa aktarımı için Derlemeler sekmesinden ExportOptions.plist dosyasını seçebilirsin.']),
        ],
        command: flutter ? 'flutter build ipa --release' : iosScheme && !snapshot.expoManaged && host !== 'windows'
          ? `xcodebuild archive -scheme ${shellQuote(iosScheme)}` : undefined,
        actions: [targetAction(targets, iosTargetId, flutter ? 'iOS IPA derle' : 'Xcode arşivi oluştur', 'Bu projede yerel iOS arşiv hedefi kullanılamıyor.')],
      },
      {
        id: 'ios_upload', phase: 'ios', number: 8,
        title: 'Xcode Organizer veya Transporter ile yükle',
        summary: 'Xcode arşivini veya IPA paketini Apple’a gönder.',
        details: [
          'Xcode Organizer’da arşivi seç ve Distribute App → App Store Connect → Upload adımlarını izle.',
          'Transporter’ı kullanıyorsan IPA paketini uygulamaya ekle ve teslim et.',
          'İşleme tamamlandığında yüklemeyi App Store Connect’te veya TestFlight’ta doğrula.',
        ],
        command: host !== 'windows' && host !== 'linux' && (archive || flutter)
          ? `open ${shellQuote(detectedOutput(archive, snapshot.path, 'build/ios/archive/Runner.xcarchive'))}` : undefined,
        actions: [
          archive ? { label: 'Arşivi Xcode’da aç', action: { kind: 'openArtifact', path: archive.path }, reason: xcodeReason }
            : { label: 'Xcode’u aç', action: { kind: 'xcode' }, reason: xcodeReason },
          { label: 'Transporter’ı aç', action: { kind: 'transporter' }, reason: transporterReason },
          { label: 'Transporter’ı edin', action: { kind: 'transporterStore' } },
          outputAction(ipa, 'IPA dosyasını göster'),
        ],
      },
      {
        id: 'ios_asc', phase: 'ios', number: 9,
        title: 'App Store Connect sürümünü incelemeye gönder',
        summary: 'Yüklenen yapıyı ilgili mağaza sürümüyle ilişkilendir ve incelemeye gönder.',
        details: [
          `App Store Connect → Uygulamalarım bölümünde ${snapshot.name} uygulamasını aç ve yeni sürümü oluştur.`,
          'Türkçe ve İngilizce “Bu Sürümdeki Yenilikler” metinlerini ekle.',
          'Yüklenecek yapıyı seç, sürüm ayrıntılarını doğrula ve incelemeye gönder.',
        ],
        actions: [appStoreAction, notesAction],
      },
    );
  }

  steps.push({
    id: 'git_tag', phase: 'archive', number: 10,
    title: 'Sürüm commit’i ve Git etiketi oluştur',
    summary: `Yayınlanan sürümü Git geçmişinde ${versionCommand} etiketiyle kaydet.`,
    details: [
      'Commit’e alınacak sürüm dosyalarını ve Git etiketini onay ekranında gözden geçir.',
      'Etiket, ileride hangi commit’in mağazaya yüklenen sürümü ürettiğini bulmanı sağlar.',
    ],
    command: gitCommitHint,
    actions: [
      { label: 'Commit ve etiket oluştur', action: { kind: 'commitTag' }, reason: gitReason },
    ],
  });
  return steps;
}
