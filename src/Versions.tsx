import { useState } from 'react';
import { ArrowRight, Check, FileCode, GitBranch, ScanLine, Tag } from 'lucide-react';
import { releaseIdentity } from './presentation';
import type { CommitPreview, ProjectDetails, VersionPreview } from './types';
import { Button, Glyph, PageTitle, Pill, SectionHead } from './ui';

export function Versions({ details, busy, commitBusy, canSync, onPreview, onApply, onPreviewCommit, onCommit, onTag }: {
  details: ProjectDetails;
  busy: boolean;
  commitBusy: boolean;
  canSync: boolean;
  onPreview: (version: string, buildNumber: string | null) => Promise<VersionPreview | undefined>;
  onApply: (sync: boolean) => Promise<boolean>;
  onPreviewCommit: () => Promise<CommitPreview | undefined>;
  onCommit: (stamp: string, tag: string) => Promise<boolean>;
  onTag: (tag: string) => Promise<boolean>;
}) {
  const { snapshot, git } = details;
  const current = releaseIdentity(snapshot);
  const canEdit = snapshot.versionSources.some((source) => source.editable);
  const supportsBuild = (canEdit && snapshot.kind === 'flutter') || snapshot.versionSources.some((source) => source.editable && source.buildNumber !== null);
  const needsBuildNumber = snapshot.kind === 'flutter';
  const [version, setVersion] = useState(current.version?.includes(' / ') ? '' : current.version ?? '');
  const [number, setNumber] = useState(current.buildNumber?.includes(' / ') ? '' : current.buildNumber ?? '');
  const [preview, setPreview] = useState<VersionPreview | undefined>();
  const [sync, setSync] = useState(true);
  const [commitPreview, setCommitPreview] = useState<CommitPreview | undefined>();
  const [tagName, setTagName] = useState(current.version && !current.key.includes(' / ') ? `v${current.key}` : '');
  const [confirmTag, setConfirmTag] = useState(false);
  const canQuickBump = /^\d+\.\d+(?:\.\d+)?(?:[-+].*)?$/.test(current.version ?? '');
  const canBumpBuild = supportsBuild && /^\d+$/.test(current.buildNumber ?? '');

  function bump(component: 'major' | 'minor' | 'patch' | 'build') {
    if (component !== 'build' && current.version && canQuickBump) {
      const [major, minor, patch = 0n] = current.version.split(/[-+]/)[0].split('.').map(BigInt);
      const nextVersion = {
        major: [major + 1n, 0n, 0n],
        minor: [major, minor + 1n, 0n],
        patch: [major, minor, patch + 1n],
      }[component];
      setVersion(nextVersion.join('.'));
    }
    if (canBumpBuild && current.buildNumber) setNumber(String(BigInt(current.buildNumber) + 1n));
    setPreview(undefined);
  }

  return <>
    <PageTitle title="Sürüm yönetimi" description="Sürüm değerlerini doğrulayın ve proje dosyalarına uygulayın." />
    <div className="detail-grid">
      <section className="panel version-form">
        <SectionHead title="Yeni sürüm" detail={current.version ? `Mevcut sürüm ${current.key}` : 'Mevcut sürüm algılanamadı'} action={<Glyph><Tag /></Glyph>} />
        <div className="section-body">
          {canEdit ? <>
            <div className="field-grid">
              <label className="field"><span>Sürüm</span><input name="version" placeholder="1.2.3" value={version} disabled={busy} onChange={(event) => { setVersion(event.target.value); setPreview(undefined); }} /></label>
              {supportsBuild && <label className="field"><span>Yapı numarası</span><input name="buildNumber" placeholder="42" value={number} disabled={busy} onChange={(event) => { setNumber(event.target.value); setPreview(undefined); }} /></label>}
            </div>
            {(canQuickBump || canBumpBuild) && <div className="quick-actions" aria-label="Hızlı sürüm artırma">
              {canQuickBump && (['patch', 'minor', 'major'] as const).map((part) => <Button key={part} variant="quiet" onClick={() => bump(part)} disabled={busy}>{part === 'patch' ? 'Düzeltme' : part === 'minor' ? 'Alt sürüm' : 'Ana sürüm'} +1</Button>)}
              {canBumpBuild && <Button variant="quiet" onClick={() => bump('build')} disabled={busy}>Yapı +1</Button>}
            </div>}
            <div className="section-actions">
              <Button variant="primary" disabled={!version.trim() || busy || (needsBuildNumber && !number.trim())} onClick={async () => setPreview(await onPreview(version.trim(), supportsBuild ? number.trim() || null : null))}><ScanLine /> Önizle</Button>
            </div>
          </> : <p className="muted">Taramada otomatik güncellenebilen bir sürüm kaynağı bulunamadı. Proje dosyalarındaki sürümü düzenleyip projeyi yenileyin.</p>}
        </div>
      </section>

      <section className="panel">
        <SectionHead title="Sürüm kaynakları" detail="Projeden okunan değerler" />
        {snapshot.versionSources.length > 0 ? <ul className="version-sources">
          {snapshot.versionSources.map((source, index) => <li key={`${source.path}-${index}`}>
            <Glyph color="blue" size="small"><FileCode /></Glyph>
            <div><strong>{source.label}</strong><small title={source.path}>{source.path}</small></div>
            <Pill color={source.editable ? 'teal' : 'neutral'}>{[source.version, source.buildNumber].filter(Boolean).join('+') || '—'}</Pill>
          </li>)}
        </ul> : <p className="panel-message">Bu projede okunabilir bir sürüm kaynağı bulunamadı.</p>}
      </section>
    </div>

    {preview && <section className="panel">
      <SectionHead title="Değişiklik önizlemesi" detail={preview.changes.length ? `${preview.changes.length} dosya güncellenecek` : 'Dosyalar seçtiğiniz sürüm değerleriyle eşleşiyor.'} />
      {preview.changes.length > 0 && <>
        <div className="table-scroll">
          <table className="data-table version-diff">
            <thead><tr><th>Dosya</th><th>Mevcut değer</th><th /><th>Yeni değer</th></tr></thead>
            <tbody>{preview.changes.map((change) => <tr key={change.path}>
              <td>{change.path}</td><td><code>{change.before}</code></td><td><ArrowRight size={15} /></td><td><code>{change.after}</code></td>
            </tr>)}</tbody>
          </table>
        </div>
        {snapshot.kind === 'flutter' && <label className="toggle-line version-sync">
          <input type="checkbox" checked={canSync && sync} disabled={busy || !canSync} onChange={(event) => setSync(event.target.checked)} />
          {canSync ? 'Uyguladıktan sonra flutter pub get çalıştır' : 'Flutter Pub Get şu anda çalıştırılamıyor'}
        </label>}
        <div className="section-actions panel-actions">
          <Button onClick={() => setPreview(undefined)} disabled={busy}>Vazgeç</Button>
          <Button variant="primary" onClick={async () => { if (await onApply(canSync && sync)) setPreview(undefined); }} disabled={busy}><Check /> Dosyalara uygula</Button>
        </div>
      </>}
    </section>}

    {git.branch && <section className="panel" id="release-commit">
      <SectionHead title="Sürüm commit’i ve Git etiketi" detail={git.lastTag ? `Son etiket ${git.lastTag}` : 'Bu depoda sürüm etiketi bulunamadı.'} action={<Glyph color="lilac"><GitBranch /></Glyph>} />
      <div className="section-body tag-section">
        <label className="field"><span>Etiket adı</span><input value={tagName} onChange={(event) => { setTagName(event.target.value); setConfirmTag(false); }} disabled={commitBusy} /></label>
        <Button variant="primary" disabled={commitBusy || !tagName.trim()} onClick={async () => {
          setConfirmTag(false);
          setCommitPreview(await onPreviewCommit());
        }}><GitBranch /> Commit ve etiketi önizle</Button>
        <Button disabled={commitBusy || !tagName.trim()} onClick={async () => {
          setCommitPreview(undefined);
          if (!confirmTag) {
            setConfirmTag(true);
            return;
          }
          if (await onTag(tagName.trim())) setConfirmTag(false);
        }}><Tag /> {confirmTag ? 'HEAD üzerinde etiketi oluştur' : 'Yalnızca etiket oluştur'}</Button>
      </div>
      {confirmTag && <p className="tag-confirm">Etiket, mevcut Git HEAD commit’ini işaretler.</p>}
      {commitPreview && <div className="section-body commit-preview">
        {commitPreview.files.length > 0 ? <>
          <strong>Commit mesajı <code>{commitPreview.message}</code></strong>
          <p className="muted">Aşağıdaki dosyalardaki tüm değişiklikler sürüm commit’ine alınır.</p>
          <ul>{commitPreview.files.map((path) => <li key={path}><code>{path}</code></li>)}</ul>
        </> : <p className="muted">Takip edilen sürüm dosyalarında değişiklik bulunmadı. Etiket mevcut HEAD’e eklenecek.</p>}
        <div className="section-actions">
          <Button disabled={commitBusy} onClick={() => setCommitPreview(undefined)}>Vazgeç</Button>
          <Button variant="primary" disabled={commitBusy || !tagName.trim()} onClick={async () => {
            if (await onCommit(commitPreview.stamp, tagName.trim())) setCommitPreview(undefined);
          }}><Check /> {commitPreview.files.length ? 'Commit ve etiketi oluştur' : 'Etiketi oluştur'}</Button>
        </div>
      </div>}
    </section>}
  </>;
}
