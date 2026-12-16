import {
  ArrowRight, Check, ChevronRight, CircleAlert, ClipboardList, ExternalLink,
  GitBranch, Hammer, PackageOpen, Tag,
} from 'lucide-react';
import { checklistSteps } from './checklist';
import { abbreviatedPath, formatDate, platformName, projectKinds, releaseIdentity } from './presentation';
import type { BuildRecord, BuildTarget, Platform, ProjectDetails } from './types';
import { Artifacts, Button, ChecklistItem, EmptyPanel, Glyph, PageTitle, Pill, PlatformIcon, ProjectGlyph, SectionHead, TargetGlyph } from './ui';

interface OverviewProps {
  details: ProjectDetails;
  completed: string[];
  lastBuild?: BuildRecord;
  showVersions: () => void;
  showBuilds: (target?: BuildTarget) => void;
  showChecklist: () => void;
  toggleStep: (id: string) => void;
  openArtifact: (path: string) => void;
  revealArtifact: (path: string) => void;
  openStore: (platform: Platform) => void;
}

export function Overview({
  details, completed, lastBuild, showVersions, showBuilds, showChecklist,
  toggleStep, openArtifact, revealArtifact, openStore,
}: OverviewProps) {
  const { snapshot, git, targets } = details;
  const { version, buildNumber } = releaseIdentity(snapshot);
  const steps = checklistSteps(details);
  const done = steps.filter(({ id }) => completed.includes(id)).length;
  const platformTargets = targets.filter((target) => target.platform);
  const visibleTargets = (platformTargets.length ? platformTargets : targets).slice(0, 3);
  const pendingSteps = steps.filter(({ id }) => !completed.includes(id));
  const summarySteps = (pendingSteps.length ? pendingSteps : steps).slice(0, 3);

  return <>
    <PageTitle title="Genel bakış" description="Sürüm, derleme ve yayın durumunu tek ekrandan takip edin." actions={<>
      <Button onClick={showVersions}><Tag /> Sürümü düzenle</Button>
      <Button variant="primary" onClick={() => showBuilds()}><Hammer /> Derleme başlat</Button>
    </>} />

    <section className="project-banner" aria-label="Seçili proje">
      <div className="banner-decoration" aria-hidden="true">
        <span /><span /><span /><span /><span /><span />
      </div>
      <div className="project-banner-content">
        <div className="banner-eyebrow"><span /> SEÇİLİ PROJE</div>
        <div className="banner-project">
          <ProjectGlyph kind={snapshot.kind} size="large" />
          <div>
            <h2>{snapshot.name}</h2>
            <p title={snapshot.path}>{abbreviatedPath(snapshot.path)}</p>
          </div>
        </div>
      </div>
      <div className="banner-platforms" aria-label="Proje teknolojisi ve platformları">
        <span>{snapshot.expoManaged ? 'React Native · Expo' : projectKinds[snapshot.kind].label}</span>
        {snapshot.platforms.map((platform) => <span key={platform}><PlatformIcon platform={platform} /> {platformName(platform)}</span>)}
      </div>
    </section>

    <div className="metric-grid">
      <Metric icon={Tag} color="teal" label="Mevcut sürüm" value={version ?? '—'} detail={buildNumber ? `Yapı numarası ${buildNumber}` : 'Yapı numarası bulunamadı'} />
      <Metric icon={GitBranch} color="lilac" label="Git dalı" value={git.branch ?? '—'} detail={git.branch ? (git.dirtyCount === 0 ? 'Çalışma ağacı temiz' : `${git.dirtyCount} yerel değişiklik`) : 'Git dalı bulunamadı'} dot={git.branch ? (git.dirtyCount === 0 ? 'green' : 'amber') : undefined} />
      <Metric icon={ClipboardList} color="blue" label="Yayın kontrolü" value={`${done} / ${steps.length}`} detail="Tamamlanan adımlar" />
      <Metric icon={PackageOpen} color="amber" label="Derleme çıktıları" value={String(snapshot.artifacts.length)} detail={lastBuild?.finishedAt ? `Son derleme ${formatDate(lastBuild.finishedAt)}` : 'Projede bulunan paketler'} />
    </div>

    <div className="overview-grid">
      <section className="panel">
        <SectionHead title="Derleme hedefleri" detail="Seçili projenin yerel komutları" action={<button className="text-button section-link" onClick={() => showBuilds()}>Tüm hedefler <ArrowRight size={15} /></button>} />
        <div className="panel-list">
          {visibleTargets.length ? visibleTargets.map((target) => <button type="button" className="list-action" key={target.id} onClick={() => showBuilds(target)}>
            <TargetGlyph target={target} />
            <span className="list-name"><strong>{target.label}</strong><small>{target.enabled ? target.description : target.reason || target.description}</small></span>
            <ChevronRight size={17} className="list-chevron" />
          </button>) : <EmptyPanel icon={Hammer} title="Yerel derleme hedefi yok" description="Proje klasöründe algılanan hedefler burada görünür." />}
        </div>
      </section>

      <section className="panel">
        <SectionHead title="Sürüm rehberi" detail={done === steps.length ? 'Tüm adımlar tamamlandı' : `${steps.length - done} adım kaldı`} action={<button className="text-button section-link" onClick={showChecklist}>Rehberi aç <ArrowRight size={15} /></button>} />
        <div className="overview-checks">
          <div className="progress-track" role="progressbar" aria-label="Yayın adımları" aria-valuemin={0} aria-valuemax={steps.length} aria-valuenow={done}>
            <span style={{ width: `${done / steps.length * 100}%` }} />
          </div>
          {summarySteps.map((step) => <ChecklistItem key={step.id} title={step.title} done={completed.includes(step.id)} onChange={() => toggleStep(step.id)} />)}
        </div>
      </section>
    </div>

    <section className="panel artifacts-panel" id="derleme-ciktilari">
      <SectionHead title="Derleme çıktıları" detail="Proje klasöründen algılanan paketler" action={<Pill>{snapshot.artifacts.length} dosya</Pill>} />
      <Artifacts artifacts={snapshot.artifacts} open={openArtifact} reveal={revealArtifact} />
    </section>

    {(details.checks.length > 0 || snapshot.warnings.length > 0 || snapshot.platforms.length > 0) && <div className="overview-grid overview-bottom">
      <section className="panel">
        <SectionHead title="Geliştirme ortamı" detail="Bu cihazda algılanan araçlar" />
        {details.checks.length > 0 ? <ul className="environment-list">
          {details.checks.map((check) => <li key={check.label}>
            <span className={check.available ? 'environment-ok' : 'environment-missing'}>{check.available ? <Check size={17} /> : <CircleAlert size={17} />}</span>
            <div><strong>{check.label}</strong><small>{check.detail}</small></div>
          </li>)}
        </ul> : <p className="panel-message">Bu proje için yerel araç denetimi bulunamadı.</p>}
      </section>
      <section className="panel">
        <SectionHead title={snapshot.warnings.length ? 'Proje uyarıları' : 'Mağaza konsolları'} />
        {snapshot.warnings.length > 0 && <ul className="warnings-list">{snapshot.warnings.map((warning) => <li key={warning}><CircleAlert size={17} /><span>{warning}</span></li>)}</ul>}
        {snapshot.platforms.map((platform) => <button type="button" className="list-action store-link" onClick={() => openStore(platform)} key={platform}>
          <Glyph color={platform === 'ios' ? 'lilac' : 'green'}><PlatformIcon platform={platform} /></Glyph>
          <span className="list-name"><strong>{platform === 'ios' ? 'App Store Connect' : 'Google Play Console'}</strong>
            {snapshot.applicationIds?.filter((item) => item.platform === platform).map(({ id }) => <small key={id} className="application-id">{id}</small>)}
          </span>
          <ExternalLink size={16} className="list-chevron" />
        </button>)}
      </section>
    </div>}
  </>;
}

function Metric({ icon: Icon, color, label, value, detail, dot }: {
  icon: typeof Tag;
  color: string;
  label: string;
  value: string;
  detail: string;
  dot?: 'green' | 'amber';
}) {
  return <div className="metric-card">
    <div className="metric-label"><Glyph color={color} size="small"><Icon /></Glyph><span>{label}</span></div>
    <strong className="metric-value" title={value}>{value}</strong>
    <div className="metric-detail" title={detail}>{dot && <span className={`inline-dot inline-dot-${dot}`} />}{detail}</div>
  </div>;
}
