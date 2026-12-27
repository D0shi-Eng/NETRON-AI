/**
 * صفحة الوكلاء: الأدوات وسياسة كل أداة، المهارات المحمّلة، وتشغيلات الوكلاء.
 */

import { t } from '../i18n';
import { TOOLS } from '../settings/Settings';
import type { PolicyDecision } from '../shared';
import { Dot, Icon, Panel } from '../ui/primitives';
import type { ViewProps } from './context';

const DECISIONS: (PolicyDecision | 'default')[] = ['default', 'allow', 'ask', 'deny'];

export function AgentsView({ store, settings, lang, name }: ViewProps) {
  const agents = settings.agents;
  const setAgents = (patch: Partial<typeof agents>) => store.persist({ ...settings, agents: { ...agents, ...patch } });
  const policy = agents.toolPolicy;
  const tools = store.tools.length ? store.tools : TOOLS.map((name) => ({ name, description: '' }));
  const setPolicy = (tool: string, value: PolicyDecision | 'default') =>
    store.persist({ ...settings, agents: { ...settings.agents, toolPolicy: { ...policy, [tool]: value } } });
  return (
    <div className="page">
      <div className="page-head">
        <h2>{t(lang, 'agentsTitle')}</h2>
        <p>{t(lang, 'agentsSub', { name })}</p>
      </div>
      <div className="grid-3">
        <Panel title={t(lang, 'tools')} aside={<span className="tag">{tools.length}</span>} className="span-2">
          <div className="tool-grid">
            {tools.map(({ name: tool, description }) => (
              <div key={tool} className="tool-card" title={description}>
                <Icon name={tool === 'shell' ? 'terminal' : tool === 'computer' ? 'hand' : tool.includes('file') ? 'memory' : tool === 'swarm' ? 'agents' : 'bolt'} />
                <b>{tool}</b>
                {description ? <small className="muted">{description}</small> : null}
                <div className="seg">
                  {DECISIONS.map((value) => (
                    <button key={value} className={(policy[tool] || 'default') === value ? `on ${value}` : ''} onClick={() => setPolicy(tool, value)} aria-pressed={(policy[tool] || 'default') === value}>{t(lang, `policy_${value}`)}</button>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </Panel>
        <Panel title={t(lang, 'skillsTitle')} aside={<span className="tag ok">{store.skills.length}</span>}>
          <ul className="skill-list">
            {store.skills.map((skill) => (
              <li key={skill.name} className={skill.active ? 'on' : ''}>
                <Dot on={skill.active} />
                <div><b>{skill.name}</b><small dir="auto">{skill.description}</small></div>
                <button
                  className={`btn ${skill.active ? '' : 'ghost'} skill-toggle`}
                  onClick={() => void store.setSkill(skill.active ? null : skill.name)}
                  aria-pressed={skill.active}
                >
                  {skill.active ? t(lang, 'skillActiveOff') : t(lang, 'skillActivate')}
                </button>
              </li>
            ))}
          </ul>
          {(store.data?.skillErrors ?? []).length ? (
            <div className="skill-errors">
              <small>{t(lang, 'skillsRejected')}</small>
              {(store.data?.skillErrors ?? []).map((e) => (
                <p key={e.path}><code dir="ltr">{e.path}</code> — <span dir="ltr">{e.reason}</span></p>
              ))}
            </div>
          ) : null}
        </Panel>
        <Panel title={t(lang, 'runsTitle')} className="span-2">
          {store.runs.length === 0 ? <p className="muted">{t(lang, 'idleAgents')}</p> : null}
          <ul className="act-list">
            {store.runs.slice(0, 12).map((run) => <li key={run.id}><Icon name="terminal" size={13} /><span>{run.title} {run.detail ? `· ${run.detail}` : ''}</span><em>{run.at.slice(11, 16)}</em></li>)}
          </ul>
        </Panel>
        {/* المحرر الوحيد لإعدادات الوكلاء (كان مكرراً في تبويب الإعدادات وهنا للعرض فقط) */}
        <Panel title={t(lang, 'policy')}>
          <label className="field">{t(lang, 'steps')} {agents.maxSteps}
            <input type="range" min={1} max={24} value={agents.maxSteps} onChange={(e) => setAgents({ maxSteps: Number(e.target.value) })} />
          </label>
          <label className="field">{t(lang, 'temperature')} {agents.temperature.toFixed(2)}
            <input type="range" min={0} max={1.5} step={0.05} value={agents.temperature} onChange={(e) => setAgents({ temperature: Number(e.target.value) })} />
          </label>
          <div className="switches">
            <button className={`switch ${agents.workspaceOnly ? 'on' : ''}`} aria-pressed={agents.workspaceOnly} onClick={() => setAgents({ workspaceOnly: !agents.workspaceOnly })}><i />{t(lang, 'workspace')}</button>
            <button className={`switch ${agents.allowDangerousShell ? 'on' : ''}`} aria-pressed={agents.allowDangerousShell} onClick={() => setAgents({ allowDangerousShell: !agents.allowDangerousShell })}><i />{t(lang, 'danger')}</button>
            <button className={`switch ${agents.swarmEnabled ? 'on' : ''}`} aria-pressed={agents.swarmEnabled} onClick={() => setAgents({ swarmEnabled: !agents.swarmEnabled })}><i />{t(lang, 'swarm')}</button>
          </div>
          <label className="field">{t(lang, 'swarmMax')} {agents.swarmMaxConcurrent}
            <input type="range" min={0} max={64} value={Math.min(64, agents.swarmMaxConcurrent)} onChange={(e) => setAgents({ swarmMaxConcurrent: Number(e.target.value) })} />
          </label>
          <label className="field">{t(lang, 'swarmSteps')} {agents.swarmWorkerSteps}
            <input type="range" min={1} max={48} value={agents.swarmWorkerSteps} onChange={(e) => setAgents({ swarmWorkerSteps: Number(e.target.value) })} />
          </label>
        </Panel>
      </div>
    </div>
  );
}
