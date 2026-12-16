import {
  ClipboardCheck, CodeXml, Copy, ExternalLink, FileText, FolderOpen, GitCommitHorizontal,
  Hammer, PackageOpen, RotateCcw, Save, Smartphone, Tag, Terminal,
} from 'lucide-react';
import { checklistSteps, guidePhases, type GuideAction, type GuideStep } from './checklist';
import type { Host, Notes, ProjectDetails } from './types';
import { Button, ChecklistItem, Glyph, IconButton, PageTitle, Pill, SectionHead } from './ui';

interface GuideProps {
  details: ProjectDetails;
  host: Host;
  completed: string[];
  releaseKey: string;
  busy: boolean;
  buildRunning: boolean;
  toggle: (id: string) => void;
  reset: () => void;
  onAction: (action: GuideAction) => void;
  onCopy: (command: string) => void;
}

export function Checklist({ details, host, completed, releaseKey, busy, buildRunning, toggle, reset, onAction, onCopy }: GuideProps) {
  const steps = checklistSteps(details, host);
  const done = steps.filter(({ id }) => completed.includes(id)).length;
  const percentage = Math.floor(done / steps.length * 100);
  const phaseIcons = { preparation: CodeXml, version: Tag, android: Smartphone, ios: PackageOpen, archive: GitCommitHorizontal };

  return <>
    <PageTitle title="Detaylı sürüm rehberi" description={
      releaseKey === 'unversioned'
        ? 'Projenin yayın hazırlığını adım adım takip edin.'
        : `Sürüm ${releaseKey} için hazırlık, derleme ve mağaza yayını.`
    } actions={<Button onClick={reset} disabled={busy || done === 0}><RotateCcw /> Listeyi sıfırla</Button>} />
    <section className="panel guide-progress" aria-label="Yayın ilerlemesi">
      <SectionHead title={`${done} / ${steps.length} adım tamamlandı`} action={<Pill color={done === steps.length ? 'green' : 'teal'}>%{percentage}</Pill>} />
      <div className="progress-track" role="progressbar" aria-label="Tamamlanan yayın adımları" aria-valuemin={0} aria-valuemax={steps.length} aria-valuenow={done}>
        <span style={{ width: `${percentage}%` }} />
      </div>
    </section>
    <div className="guide-phases">
      {guidePhases.map((phase) => {
        const phaseSteps = steps.filter((step) => step.phase === phase.id);
        if (!phaseSteps.length) return null;
        const PhaseIcon = phaseIcons[phase.id];
        return <section className="guide-phase" key={phase.id} aria-labelledby={`guide-phase-${phase.id}`}>
          <div className="guide-phase-heading">
            <Glyph color={phase.color}><PhaseIcon /></Glyph>
            <h2 id={`guide-phase-${phase.id}`}>{phase.number}. {phase.title}</h2>
          </div>
          <div className="guide-step-list">
            {phaseSteps.map((step) => <GuideStepCard key={step.id} step={step} done={completed.includes(step.id)}
              busy={busy} buildRunning={buildRunning} toggle={() => toggle(step.id)} onAction={onAction} onCopy={onCopy} />)}
          </div>
        </section>;
      })}
    </div>
  </>;
}

const guideActionIcons = {
  target: Terminal,
  versions: Tag,
  notes: FileText,
  commitTag: GitCommitHorizontal,
  openStore: ExternalLink,
  revealArtifact: FolderOpen,
  openArtifact: Hammer,
  transporter: PackageOpen,
  xcode: Hammer,
  transporterStore: ExternalLink,
  outputs: FolderOpen,
};

function GuideStepCard({ step, done, busy, buildRunning, toggle, onAction, onCopy }: {
  step: GuideStep;
  done: boolean;
  busy: boolean;
  buildRunning: boolean;
  toggle: () => void;
  onAction: (action: GuideAction) => void;
  onCopy: (command: string) => void;
}) {
  const unavailableReasons = [...new Set(step.actions.map(({ reason }) => reason).filter(Boolean))];
  const hasBuildAction = step.actions.some(({ action }) => action.kind === 'target' || action.kind === 'commitTag');
  const command = step.command;
  return <article className={`panel guide-step${done ? ' guide-step-done' : ''}`} aria-label={`${step.number}. adım`}>
    <div className="guide-step-heading">
      <span className="guide-step-number">Adım {step.number}</span>
      <ChecklistItem title={step.title} description={step.summary} done={done} onChange={toggle} />
    </div>
    <div className="guide-step-body">
      <ul className="guide-detail-list">{step.details.map((detail) => <li key={detail}>{detail}</li>)}</ul>
      {command && <div className="guide-command">
        <Terminal size={17} aria-hidden="true" />
        <code>{command}</code>
        <IconButton label={`${step.number}. adımın komutunu kopyala`} onClick={() => onCopy(command)} disabled={busy}><Copy size={16} /></IconButton>
      </div>}
      <div className="guide-step-actions">
        {step.actions.map(({ label, action, reason }, index) => {
          const ActionIcon = guideActionIcons[action.kind];
          const waiting = buildRunning && (action.kind === 'target' || action.kind === 'commitTag');
          return <Button key={label} variant={index === 0 ? 'primary' : 'secondary'} disabled={busy || waiting || Boolean(reason)}
            title={reason} onClick={() => onAction(action)}><ActionIcon /> {label}</Button>;
        })}
      </div>
      {unavailableReasons.map((reason) => <p key={reason} className="guide-action-reason">{reason}</p>)}
      {buildRunning && hasBuildAction && !unavailableReasons.length && <p className="guide-action-reason">Çalışan derleme tamamlandığında bu adımın komutunu başlatabilirsiniz.</p>}
    </div>
  </article>;
}

export function NotesEditor({ notes, saved, busy, gitAvailable, onChange, onSave, onGenerate, onCopy }: {
  notes: Notes;
  saved: Notes;
  busy: boolean;
  gitAvailable: boolean;
  onChange: (notes: Notes) => void;
  onSave: () => void;
  onGenerate: () => void;
  onCopy: (text: string) => void;
}) {
  const dirty = notes.tr !== saved.tr || notes.en !== saved.en;
  return <>
    <PageTitle title="Sürüm notları" description="Mağazalarda yayınlanacak Türkçe ve İngilizce metinleri düzenleyin." actions={<>
      {gitAvailable && <Button onClick={onGenerate} disabled={busy}><GitCommitHorizontal /> Git’ten oluştur</Button>}
      <Button variant="primary" onClick={onSave} disabled={busy || !dirty}><Save /> Notları kaydet</Button>
    </>} />
    {dirty && <div className="notes-state"><Pill color="amber" dot>Kaydedilmemiş değişiklik</Pill></div>}
    <div className="detail-grid notes-grid">
      {(['tr', 'en'] as const).map((language) => <section className="panel note-panel" key={language}>
        <SectionHead title={language === 'tr' ? 'Türkçe' : 'İngilizce'} action={<Pill color="lilac">{language === 'tr' ? 'TR' : 'EN'}</Pill>} />
        <div className="section-body">
          <label className="field">
            <span className="sr-only">{language === 'tr' ? 'Türkçe' : 'İngilizce'} sürüm notları</span>
            <textarea value={notes[language]} disabled={busy} onChange={(event) => onChange({ ...notes, [language]: event.target.value })} placeholder={language === 'tr' ? 'Bu sürümde neler değişti?' : 'What changed in this release?'} />
          </label>
          <div className="note-footer">
            <small>{notes[language].length} karakter</small>
            <Button onClick={() => onCopy(notes[language])} disabled={!notes[language]}><Copy /> Kopyala</Button>
          </div>
        </div>
      </section>)}
    </div>
    <div className="note-hint"><FileText size={16} /> Notlar seçili proje ve sürüm için kaydedilir.</div>
  </>;
}
