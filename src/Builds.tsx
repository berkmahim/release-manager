import { useEffect, useRef, useState } from 'react';
import { CircleAlert, CircleStop, Copy, FolderOpen, Hammer, History, Play, Terminal } from 'lucide-react';
import { filename, formatDate, formatElapsed, formatTime, isReleaseTarget } from './presentation';
import type { BuildOptions, BuildPreparation, BuildRecord, BuildTarget, ProjectKind } from './types';
import { Button, EmptyPanel, IconButton, PageTitle, Pill, SectionHead, StatusPill, TargetGlyph } from './ui';

export function Builds({
  targets, targetId, setTargetId, builds, focusedBuildId, focusBuild, active, busy, kind, preparation, setPreparation, start, cancel, pickExportOptions, copyText,
}: {
  targets: BuildTarget[];
  targetId: string | null;
  setTargetId: (targetId: string) => void;
  builds: BuildRecord[];
  focusedBuildId: string | null;
  focusBuild: (buildId: string) => void;
  active?: BuildRecord;
  busy: boolean;
  kind: ProjectKind;
  preparation: BuildPreparation;
  setPreparation: (preparation: BuildPreparation) => void;
  start: (targetId: string, options: BuildOptions) => void;
  cancel: () => void;
  pickExportOptions: () => Promise<string | null>;
  copyText: (text: string) => void;
}) {
  const selectedTarget = targets.find((target) => target.id === targetId) ?? targets.find((target) => target.enabled) ?? targets[0];
  const record = builds.find((build) => build.id === focusedBuildId) ?? builds[0];
  const disabled = busy || Boolean(active);
  const flutter = kind === 'flutter';
  const quickTargets = targets.filter((target) => ['analyze', 'lint', 'test', 'clean', 'dependencies', 'pod-install', 'git-status', 'ios-analyze', 'ios-test', 'android-lint', 'android-test'].includes(target.id));
  const podTarget = targets.find((target) => target.id === 'pod-install');
  const releaseTargets = targets.some(({ id }) => isReleaseTarget(id));
  return <>
    <PageTitle title="Derlemeler" description="Yerel komutları çalıştırın ve derleme günlüklerini izleyin." actions={active ? <Button variant="danger" disabled={busy} onClick={cancel}><CircleStop /> Derlemeyi durdur</Button> : undefined} />
    {releaseTargets && <section className="panel">
      <SectionHead title="Derleme öncesi seçenekler" detail="Bu proje için kaydedilir." />
      <div className="section-body preparation-options">
        <label className="toggle-line"><input type="checkbox" checked={preparation.clean} disabled={disabled}
          onChange={(event) => setPreparation({ ...preparation, clean: event.target.checked })} />{flutter ? 'flutter clean' : 'Derleme önbelleğini temizle'}</label>
        {flutter && <label className="toggle-line"><input type="checkbox" checked={preparation.clean || preparation.pubGet} disabled={disabled || preparation.clean}
          onChange={(event) => setPreparation({ ...preparation, pubGet: event.target.checked })} />flutter pub get</label>}
        {podTarget && <label className="toggle-line" title={podTarget.reason ?? undefined}><input type="checkbox" checked={preparation.podInstall}
          disabled={disabled || !podTarget.enabled} onChange={(event) => setPreparation({ ...preparation, podInstall: event.target.checked })} />iOS pod install</label>}
        {preparation.clean && flutter && <small className="muted">Flutter Clean’den sonra Pub Get otomatik çalışır.</small>}
        {podTarget && !podTarget.enabled && <small className="muted">{podTarget.reason}</small>}
      </div>
    </section>}
    {quickTargets.length > 0 && <section className="panel">
      <SectionHead title="Hızlı komutlar" />
      <div className="section-body preparation-options">
        {quickTargets.map((target) => <Button key={target.id} title={target.reason ?? undefined} disabled={disabled || !target.enabled} onClick={() => {
          if (target.requiresSimulator || target.schemes.length > 1 || (target.modules?.length ?? 0) > 1) {
            setTargetId(target.id);
          } else {
            start(target.id, { scheme: target.defaultScheme ?? undefined, module: target.defaultModule ?? undefined });
          }
        }}><Terminal /> {target.label}</Button>)}
      </div>
    </section>}
    <div className="detail-grid build-grid">
      <section className="panel target-panel">
        <SectionHead title="Derleme hedefleri" />
        {targets.length ? <div className="panel-list" aria-label="Derleme hedefi seç">
          {targets.map((target) => <button type="button" className={`target-option ${selectedTarget?.id === target.id ? 'target-selected' : ''}`} aria-pressed={selectedTarget?.id === target.id} onClick={() => setTargetId(target.id)} key={target.id}>
            <TargetGlyph target={target} />
            <span className="list-name"><strong>{target.label}</strong><small>{target.description}</small></span>
            {!target.enabled ? <Pill color="amber">Kısıtlı</Pill> : <span className="radio-mark" aria-hidden="true" />}
          </button>)}
        </div> : <EmptyPanel icon={Hammer} title="Derleme hedefi bulunamadı" description="Yerel hedefler, seçili proje ve platforma göre otomatik belirlenir." />}
      </section>
      <section className="panel build-config">
        <SectionHead title="Derleme ayarları" detail={selectedTarget?.label || 'Hedef seçildiğinde ayarlar burada görünür.'} />
        {selectedTarget && <BuildConfiguration key={selectedTarget.id} target={selectedTarget} disabled={disabled} flutter={flutter} preparation={preparation} start={start} pickExportOptions={pickExportOptions} />}
      </section>
    </div>
    <BuildConsole record={record} copyText={copyText} />
    <section className="panel">
      <SectionHead title="Derleme geçmişi" detail="Günlüğünü görmek için bir derleme seçin." />
      {builds.length ? <div className="table-scroll"><table className="data-table history-table">
        <thead><tr><th>Hedef</th><th>Başlangıç</th><th>Süre</th><th>Durum</th></tr></thead>
        <tbody>{builds.map((build) => <tr key={build.id} className={record?.id === build.id ? 'selected-row' : undefined}>
          <td><button className="text-button history-select" onClick={() => focusBuild(build.id)} aria-pressed={record?.id === build.id}><Terminal size={16} />{build.label}</button></td>
          <td>{formatDate(build.startedAt)}</td>
          <td>{build.finishedAt ? formatElapsed(build.startedAt, build.finishedAt) : '—'}</td>
          <td><StatusPill status={build.status} /></td>
        </tr>)}</tbody>
      </table></div> : <EmptyPanel icon={History} title="Derleme geçmişi boş" />}
    </section>
  </>;
}

function BuildConfiguration({ target, disabled, flutter, preparation, start, pickExportOptions }: {
  target: BuildTarget;
  disabled: boolean;
  flutter: boolean;
  preparation: BuildPreparation;
  start: (id: string, options: BuildOptions) => void;
  pickExportOptions: () => Promise<string | null>;
}) {
  const [scheme, setScheme] = useState(target.defaultScheme ?? '');
  const [module, setModule] = useState(target.defaultModule ?? target.modules?.[0] ?? '');
  const [variant, setVariant] = useState('');
  const [simulator, setSimulator] = useState('');
  const [exportOptionsPath, setExportOptionsPath] = useState<string | null>(null);
  const needsScheme = (target.id === 'ios-archive' || (!flutter && target.id === 'both-release') || target.schemes.length > 0) && !scheme.trim();
  const showExport = ['ios-archive', 'ios-ipa', 'both-release'].includes(target.id);
  const release = isReleaseTarget(target.id);
  return <div className="section-body build-options">
    {!target.enabled && <div className="inline-warning"><CircleAlert size={17} /><span>{target.reason || 'Bu hedef bu cihazda çalıştırılamıyor.'}</span></div>}
    {target.commandHint && <code className="command-hint">{target.commandHint}</code>}
    {target.schemes.length > 0 ? <label className="field"><span>Xcode scheme</span><select value={scheme} disabled={disabled || !target.enabled} onChange={(event) => setScheme(event.target.value)}>
      <option value="">Scheme seçin</option>
      {target.schemes.map((name) => <option key={name} value={name}>{name}</option>)}
    </select></label> : (target.id === 'ios-archive' || (!flutter && target.id === 'both-release')) && <label className="field"><span>Xcode scheme</span><input value={scheme} disabled={disabled || !target.enabled} onChange={(event) => setScheme(event.target.value)} placeholder="Ör. Runner" /></label>}
    {Boolean(target.modules?.length) && <label className="field"><span>Gradle modülü</span><select value={module} disabled={disabled || !target.enabled} onChange={(event) => setModule(event.target.value)}>
      {target.modules?.map((name) => <option key={name} value={name}>{name}</option>)}
    </select></label>}
    {!flutter && (target.platform === 'android' || target.id === 'both-release') && <label className="field"><span>Gradle varyantı</span><input value={variant} disabled={disabled || !target.enabled} onChange={(event) => setVariant(event.target.value)} placeholder="Release" /><small>Örnek productionRelease</small></label>}
    {target.requiresSimulator && <label className="field"><span>iOS simülatörü</span><input placeholder="Kurulu simülatör adı veya UUID" value={simulator} disabled={disabled || !target.enabled} onChange={(event) => setSimulator(event.target.value)} /></label>}
    {showExport && <div className="option-file">
      <label className="field"><span>IPA dışa aktarma ayarları (isteğe bağlı)</span>
        <Button onClick={async () => { const path = await pickExportOptions(); if (path) setExportOptionsPath(path); }} disabled={disabled || !target.enabled} title={exportOptionsPath ?? undefined}>
          <FolderOpen /> {exportOptionsPath ? filename(exportOptionsPath) : 'ExportOptions.plist seç'}
        </Button>
      </label>
      {exportOptionsPath && <Button variant="quiet" onClick={() => setExportOptionsPath(null)} disabled={disabled} aria-label="Dışa aktarma seçimini kaldır">Kaldır</Button>}
    </div>}
    <Button variant="primary" className="start-button" disabled={disabled || !target.enabled || needsScheme || Boolean(target.requiresSimulator && !simulator.trim())} onClick={() => start(target.id, {
      ...(release ? preparation : {}),
      scheme: scheme.trim() || undefined, module: module || undefined, variant: variant.trim() || undefined,
      simulator: simulator.trim() || undefined, exportOptionsPath: exportOptionsPath ?? undefined,
    })}><Play /> {release ? 'Derlemeyi başlat' : 'Komutu çalıştır'}</Button>
  </div>;
}

function BuildConsole({ record, copyText }: { record?: BuildRecord; copyText: (text: string) => void }) {
  const [now, setNow] = useState(Date.now);
  const scroll = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const id = record?.id;
  const running = record?.status === 'running';
  const lines = record?.lines ?? [];
  useEffect(() => {
    if (!running) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [id, running]);
  useEffect(() => { follow.current = true; }, [id]);
  useEffect(() => {
    if (scroll.current && follow.current) scroll.current.scrollTop = scroll.current.scrollHeight;
  }, [id, lines.length, lines.at(-1)?.text]);

  return <section className="console">
    <div className="console-head">
      <Terminal size={17} />
      <h2>Derleme günlüğü</h2>
      <div className="console-spacer" />
      {record && <>
        <span className="console-elapsed">{formatElapsed(record.startedAt, record.finishedAt ?? now)}</span>
        <StatusPill status={record.status} />
        <IconButton label="Günlüğü kopyala" disabled={!lines.length} onClick={() => copyText(lines.map((line) => line.text).join('\n'))}><Copy size={16} /></IconButton>
      </>}
    </div>
    <div className="console-content" ref={scroll} onScroll={() => {
      if (scroll.current) follow.current = scroll.current.scrollHeight - scroll.current.scrollTop - scroll.current.clientHeight < 40;
    }} tabIndex={0} aria-label="Derleme satırları">
      {lines.length ? lines.map((line, index) => <div className={`console-line console-${line.kind}`} key={`${line.at}-${index}`}><time>{formatTime(line.at)}</time><span>{line.text}</span></div>) :
        <p>{record ? 'Komut çıktısı bekleniyor…' : 'Bir derleme başlatın veya geçmişten bir derleme seçin.'}</p>}
    </div>
  </section>;
}
