let providers = [];
let currentProviderName = '';
let groupChatMode = false;

const chatMessages = document.getElementById('chat-messages');
const chatInput = document.getElementById('chat-input');
const chatSend = document.getElementById('chat-send');
const modelSelect = document.getElementById('model-select');
const agentSelect = document.getElementById('agent-select');
const providerBadge = document.getElementById('provider-badge');
const statTokens = document.getElementById('stat-tokens');
const sessionList = document.getElementById('session-list');

// ── Conversation Tabs ──

let tabs = {};
let activeTabId = null;
let tabCounter = 0;
const tabList = document.getElementById('tab-list');

function activeTabContainer() {
  return tabs[activeTabId]?.container;
}

function scrollBottom() {
  const c = activeTabContainer();
  if (c) c.scrollTop = c.scrollHeight;
}

function autoResize(el) {
  el.style.height = 'auto';
  el.style.height = Math.min(el.scrollHeight, 120) + 'px';
}

function createTab(name) {
  const id = 'conv-' + (++tabCounter);
  const container = document.createElement('div');
  container.className = 'tab-messages';
  container.style.cssText = 'flex:1;overflow-y:auto;display:none;min-height:0';
  chatMessages.appendChild(container);

  // Tab button
  const btn = document.createElement('button');
  btn.className = 'conv-tab';
  btn.dataset.tabId = id;
  btn.innerHTML = `<span class="tab-name">${name}</span><span class="close">✕</span>`;
  btn.querySelector('.close').addEventListener('click', e => {
    e.stopPropagation();
    closeTab(id);
  });
  btn.addEventListener('click', () => switchTab(id));
  tabList.appendChild(btn);

  tabs[id] = { id, name, container, btn, busy: false, stepEls: null, sessionId: '' };
  if (!activeTabId) switchTab(id);
  return id;
}

function switchTab(id) {
  if (activeTabId === id) return;
  // Hide old tab
  if (activeTabId && tabs[activeTabId]) {
    tabs[activeTabId].container.style.display = 'none';
    tabs[activeTabId].btn.classList.remove('active');
  }
  activeTabId = id;
  tabs[id].container.style.display = 'block';
  tabs[id].btn.classList.add('active');
  updateEmptyState();
  // Also focus input
  chatInput.focus();
}

function closeTab(id) {
  if (Object.keys(tabs).length <= 1) return;
  if (tabs[id]?.busy) return;
  tabs[id].container.remove();
  tabs[id].btn.remove();
  const remaining = Object.keys(tabs);
  delete tabs[id];
  if (activeTabId === id) {
    switchTab(remaining[0]);
  }
}

function updateEmptyState() {
  const c = activeTabContainer();
  const hasMsgs = c && c.querySelector('.msg-scroll');
  document.getElementById('empty-state').style.display = hasMsgs ? 'none' : 'flex';
}

function appendMsg(role, labelText) {
  const c = activeTabContainer();
  if (!c) return;
  const scroll = document.createElement('div');
  scroll.className = 'msg-scroll';
  const div = document.createElement('div');
  div.className = 'msg ' + role;
  const avatar = document.createElement('div');
  avatar.className = 'avatar';
  avatar.textContent = role === 'user' ? '🧑' : '⚡';
  div.appendChild(avatar);
  const body = document.createElement('div');
  body.className = 'body';
  const label = document.createElement('div');
  label.className = 'label';
  label.textContent = labelText;
  body.appendChild(label);
  const text = document.createElement('div');
  text.className = 'text';
  body.appendChild(text);
  div.appendChild(body);
  scroll.appendChild(div);
  c.appendChild(scroll);
  scrollBottom();
  return { scroll, text, body, label };
}

function setThinking(text) {
  return `<span style="color:var(--text-muted);font-size:12px">${text}</span><span class="thinking-dots"><span></span><span></span><span></span></span>`;
}

function addSteps(container, steps) {
  const wrapper = document.createElement('div');
  wrapper.className = 'plan-steps';
  const elMap = [];
  steps.forEach((s, i) => {
    const row = document.createElement('div');
    row.className = 'plan-step';
    const num = document.createElement('div');
    num.className = 'num';
    num.textContent = i + 1;
    row.appendChild(num);
    const desc = document.createElement('div');
    desc.className = 'desc';
    desc.textContent = s.description || s;
    row.appendChild(desc);
    const progress = document.createElement('div');
    progress.className = 'step-progress';
    row.appendChild(progress);
    wrapper.appendChild(row);
    elMap.push(row);
  });
  container.appendChild(wrapper);
  return elMap;
}

function hideEmpty() {
  document.getElementById('empty-state').style.display = 'none';
}

async function loadProviders() {
  try {
    const res = await fetch('/api/providers');
    if (!res.ok) return;
    const data = await res.json();
    providers = data.providers || [];
    currentProviderName = data.current || '';
    modelSelect.innerHTML = '';
    const seen = {};
    for (const p of providers) {
      if (seen[p.name]) continue;
      seen[p.name] = true;
      const opt = document.createElement('option');
      opt.value = p.name;
      const label = p.model.length > 30 ? p.model.slice(0, 30) + '…' : p.model;
      opt.textContent = p.name + ' · ' + label;
      if (p.name === currentProviderName) opt.selected = true;
      modelSelect.appendChild(opt);
    }
    updateBadge();
  } catch (_) {}
}

async function switchProvider(name) {
  try {
    const res = await fetch('/api/provider', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name }),
    });
    const data = await res.json();
    if (data.ok) {
      currentProviderName = data.name;
      updateBadge();
    }
  } catch (_) {}
}

function updateBadge() {
  const p = providers.find(x => x.name === currentProviderName);
  providerBadge.textContent = p ? (p.model.length > 35 ? p.model.slice(0, 35) + '…' : p.model) : (currentProviderName || 'unknown');
}

async function switchAgent(name) {
  await fetch('/api/agent/active', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name }),
  });
}

async function loadAgents() {
  try {
    const [agentsRes, skillsRes] = await Promise.all([
      fetch('/api/agents'),
      fetch('/api/skills'),
    ]);
    let agents = [];
    if (agentsRes.ok) agents = await agentsRes.json();
    const skills = skillsRes.ok ? await skillsRes.json() : [];

    agentSelect.innerHTML = '<option value="">Agent: None</option>';

    const allNames = new Set();
    for (const a of agents) {
      allNames.add(a.name);
      const opt = document.createElement('option');
      opt.value = a.name;
      const skillList = a.skills && a.skills.length ? ` [${a.skills.join(', ')}]` : '';
      opt.textContent = '🤖 ' + a.name + skillList;
      agentSelect.appendChild(opt);
    }
    // Also add skills that don't have an agent wrapper
    for (const s of skills) {
      if (!allNames.has(s.name)) {
        const opt = document.createElement('option');
        opt.value = s.name;
        opt.textContent = '🎭 ' + s.name + ' (skill)';
        agentSelect.appendChild(opt);
      }
    }

    const ar = await fetch('/api/agent/active');
    if (ar.ok) {
      const active = await ar.json();
      agentSelect.value = active.name || '';
    }
  } catch (_) {}
}

async function loadActiveAgent() {
  try {
    const res = await fetch('/api/agent/active');
    if (!res.ok) return;
    const data = await res.json();
    agentSelect.value = data.name || '';
  } catch (_) {}
}

// ── Agent Management ──

async function renderAgents() {
  const pane = document.getElementById('tab-agents');
  if (!pane) return;

  // Rebuild pane structure if missing (e.g. after back from skills edit)
  if (!document.getElementById('agent-list') || !document.getElementById('groupchat-agent-list')) {
    pane.innerHTML = `
      <div class="section-box" id="groupchat-config-section" style="margin-bottom:14px">
        <div class="section-title">👥 Group Chat Agents</div>
        <p style="font-size:11px;color:var(--text-dim);margin-bottom:8px">Select which agents participate in Group Chat (👥 mode)</p>
        <div id="groupchat-agent-list" class="chip-grid"></div>
      </div>
      <div id="agent-list"></div>
      <div class="add-form">
        <input id="new-agent-name" placeholder="Agent name" />
        <input id="new-agent-desc" placeholder="Description" />
        <button id="add-agent-btn">+ Add Agent</button>
      </div>`;
  }

  const [agentsRes, skillsRes] = await Promise.all([
    fetch('/api/agents'),
    fetch('/api/skills'),
  ]);
  const agents = agentsRes.ok ? await agentsRes.json() : [];
  const skills = skillsRes.ok ? await skillsRes.json() : [];

  // Group chat config
  const gcContainer = document.getElementById('groupchat-agent-list');
  if (gcContainer) {
    const gcRes = await fetch('/api/agents/groupchat/config');
    const gcAgents = gcRes.ok ? await gcRes.json() : [];
    gcContainer.innerHTML = '';
    for (const a of agents) {
      const chip = document.createElement('span');
      const active = gcAgents.includes(a.name);
      chip.className = 'chip' + (active ? ' installed' : '');
      chip.textContent = a.name;
      chip.addEventListener('click', async () => {
        const idx = gcAgents.indexOf(a.name);
        if (idx >= 0) gcAgents.splice(idx, 1);
        else gcAgents.push(a.name);
        await fetch('/api/agents/groupchat/config', {
          method: 'POST', headers: {'Content-Type': 'application/json'},
          body: JSON.stringify({agents: gcAgents}),
        });
        renderAgents();
      });
      gcContainer.appendChild(chip);
    }
    if (agents.length === 0) {
      gcContainer.innerHTML = '<span style="font-size:11px;color:var(--text-muted)">No agents yet — create one below</span>';
    }
  }

  // Agent list
  const list = document.getElementById('agent-list');
  if (!list) return;
  list.innerHTML = '';
  for (const a of agents) {
    const row = document.createElement('div');
    row.className = 'item-row';

    const nameSpan = document.createElement('span');
    nameSpan.className = 'name';
    nameSpan.textContent = a.name;
    row.appendChild(nameSpan);

    const detailSpan = document.createElement('span');
    detailSpan.className = 'detail';
    const skillNames = (a.skills || []).join(', ');
    detailSpan.textContent = (a.description || '') + (skillNames ? ` | Skills: ${skillNames}` : '');
    row.appendChild(detailSpan);

    const btn = document.createElement('button');
    btn.textContent = 'Skills';
    btn.addEventListener('click', () => showAgentSkills(a.name, skills, agents));
    row.appendChild(btn);

    const delBtn = document.createElement('button');
    delBtn.className = 'danger';
    delBtn.textContent = '✕';
    delBtn.addEventListener('click', async () => {
      if (!confirm('Delete agent "' + a.name + '"?')) return;
      await fetch('/api/agents/' + encodeURIComponent(a.name), {method: 'DELETE'});
      renderAgents();
      loadAgents();
    });
    row.appendChild(delBtn);

    list.appendChild(row);
  }
}

async function showAgentSkills(agentName, allSkills, allAgents) {
  const pane = document.getElementById('tab-agents');
  const agent = allAgents.find(a => a.name === agentName);
  if (!agent) return;

  const currentSkills = agent.skills || [];
  pane.innerHTML = `
    <div style="margin-bottom:12px"><button id="back-agents" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:4px 12px;border-radius:4px;cursor:pointer;font-size:12px">← Back to agents</button></div>
    <h3 style="margin-bottom:8px;font-size:14px">${esc(agentName)} — Skills</h3>
    <p style="font-size:11px;color:var(--text-dim);margin-bottom:10px">Click skills to toggle equip/unequip. Combined instructions are used as the agent's system prompt.</p>
    <div class="section-box">
      <div class="section-title">Equipped Skills</div>
      <div id="skill-toggles" class="chip-grid"></div>
    </div>
    <div class="add-form" style="margin-top:8px">
      <input id="agent-desc-input" value="${esc(agent.description || '')}" placeholder="Agent description" style="flex:2" />
      <button id="save-agent-skills-btn">Save</button>
    </div>`;

  const grid = document.getElementById('skill-toggles');
  for (const s of allSkills) {
    const chip = document.createElement('span');
    const equipped = currentSkills.includes(s.name);
    chip.className = 'chip' + (equipped ? ' installed' : '');
    chip.textContent = s.name;
    chip.addEventListener('click', () => {
      chip.classList.toggle('installed');
    });
    grid.appendChild(chip);
  }

  document.getElementById('back-agents').addEventListener('click', renderAgents);
  document.getElementById('save-agent-skills-btn').addEventListener('click', async () => {
    const updatedSkills = [];
    document.querySelectorAll('#skill-toggles .chip').forEach(ch => {
      if (ch.classList.contains('installed')) updatedSkills.push(ch.textContent);
    });
    const desc = document.getElementById('agent-desc-input').value.trim();
    await fetch('/api/agents/' + encodeURIComponent(agentName), {
      method: 'PUT', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({skills: updatedSkills, description: desc || undefined}),
    });
    renderAgents();
    loadAgents();
  });
}

async function addAgent(name, description) {
  await fetch('/api/agents', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({name, description}),
  });
  renderAgents();
  loadAgents();
}

// ── State ──
let activeWechatSession = null;

async function loadSessions() {
  try {
    const res = await fetch('/api/sessions');
    if (!res.ok) return;
    const sessions = await res.json();
    sessionList.innerHTML = '';
    for (const s of sessions) {
      const item = document.createElement('div');
      item.className = 'session-item';
      const preview = document.createElement('div');
      preview.className = 'preview';

      let isWechat = s.id && s.id.startsWith('wechat/');
      if (isWechat) {
        let userPart = s.id.replace('wechat/', '');
        preview.innerHTML = '💬 <span style="color:var(--green)">WeChat</span> <span style="color:var(--text-dim);font-size:11px">' + userPart.slice(0, 8) + '</span>';
        if (s.preview) {
          let sub = document.createElement('div');
          sub.style.cssText = 'margin-top:2px;opacity:0.7;font-size:11px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap';
          sub.textContent = s.preview;
          item.appendChild(sub);
        }
      } else {
        preview.textContent = s.preview || '(empty)';
      }
      item.appendChild(preview);
      item.addEventListener('click', async () => {
        activeWechatSession = isWechat ? s.id : null;
        // Check if this session is already open in a tab
        let existingTabId = null;
        for (const [tid, t] of Object.entries(tabs)) {
          if (t.sessionId === s.id) { existingTabId = tid; break; }
        }
        if (existingTabId) {
          switchTab(existingTabId);
          chatInput.focus();
          return;
        }
        // Create a new tab for this session
        const tabId = createTab(s.preview ? s.preview.slice(0, 20) : 'Session');
        switchTab(tabId);
        const tab = tabs[tabId];
        tab.sessionId = s.id;
        chatInput.value = '';
        try {
          const r = await fetch('/api/sessions/' + encodeURIComponent(s.id));
          if (!r.ok) return;
          const msgs = await r.json();
          for (const m of msgs) {
            if (m.role === 'user' || m.role === 'assistant') {
              const label = isWechat && m.role === 'user' ? 'WeChat' : (m.role === 'user' ? 'You' : 'AGIOS');
              const { text, body } = appendMsg(m.role, label);
              text.textContent = m.content;
              if (m.role === 'assistant') addHtmlPreviewButton(body, m.content);
            }
          }
        } catch (_) {}
        chatInput.focus();
      });
      sessionList.appendChild(item);
    }
  } catch (_) {}
}

function setMsgContent(msgLabel, msgContent, msgBody, stepEls, text) {
  const display = text || '(done)';
  msgLabel.textContent = msgLabel.textContent.replace(/^📋 Plan/, '✅ Result').replace(/^💬 Reply/, '');
  if (!msgLabel.textContent.includes('✅') && !msgLabel.textContent.includes('⚠')) {
    msgLabel.textContent = '✅ Result';
  }
    if (stepEls && stepEls.length > 0) {
      const existing = msgBody.querySelector('.result-text');
      if (existing) { existing.textContent = display; addHtmlPreviewBtn(msgBody, display); return; }
      const p = document.createElement('div');
      p.className = 'result-text';
      p.style.marginTop = '12px';
      p.style.lineHeight = '1.6';
      p.textContent = display;
      msgBody.appendChild(p);
    } else {
      msgContent.textContent = display;
    }
    addHtmlPreviewBtn(msgBody || msgContent.parentElement, display);
  }

async function sendMessage(text) {
  if (!text.trim()) return;
  const tab = tabs[activeTabId];
  if (!tab || tab.busy) return;
  tab.busy = true;
  chatSend.disabled = true;
  chatInput.value = '';
  chatInput.style.height = 'auto';
  hideEmpty();

  try {
    let useWechat = activeWechatSession;
    if (!useWechat) {
      try {
        const qr = await (await fetch('/api/wechat/qr')).json();
        useWechat = qr.connected;
      } catch (_) {}
    }

    const { text: userText } = appendMsg('user', useWechat ? 'WeChat' : 'You');
    userText.textContent = text;

    const { body: msgBody, label: msgLabel, text: msgContent } = appendMsg('assistant', 'AGIOS');
    msgContent.innerHTML = setThinking('Preparing');

    let finalText = '';

    if (useWechat) {
      try {
        const res = await fetch('/api/wechat/chat', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ text }),
        });
        if (res.ok) {
          const data = await res.json();
          finalText = data.reply || '';
        }
      } catch (_) {}
      if (finalText) {
        msgLabel.textContent = '💬 Reply';
        msgContent.textContent = finalText;
        addHtmlPreviewBtn(msgBody, finalText);
      } else {
        msgLabel.textContent = '⚠ Error';
        msgContent.textContent = 'Failed to send via WeChat';
      }
      scrollBottom();
      loadSessions();
      return;
    }

    if (groupChatMode) {
      try {
        const res = await fetch('/api/agents/groupchat', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ message: text }),
        });
        if (!res.ok) throw new Error('HTTP ' + res.status);
        const reader = res.body.getReader();
        const decoder = new TextDecoder();
        let buf = '', agents = {};
        while (true) {
          const { done, value } = await reader.read();
          if (done) break;
          buf += decoder.decode(value, { stream: true });
          const lines = buf.split('\n');
          buf = lines.pop() || '';
          for (const line of lines) {
            const raw = line.trim();
            if (!raw) continue;
            try {
              const ev = JSON.parse(raw);
              if (ev.type === 'router_thinking') {
                msgContent.innerHTML = setThinking('Routing');
              } else if (ev.type === 'router_result') {
                const names = (ev.selected || []).join(', ');
                msgContent.textContent = '🎯 ' + (names || 'No suitable agent');
              } else if (ev.type === 'agent_done') {
                const div = document.createElement('div');
                div.className = 'group-msg';
                const colors = ['orange', 'green', 'purple', ''];
                const ci = Object.keys(agents).indexOf(ev.agent) % colors.length;
                div.innerHTML = `<div class="agent-label ${colors[ci]}">👤 ${ev.agent}</div><div class="content">${esc(ev.content)}</div>`;
                msgBody.appendChild(div);
                msgContent.textContent = '';
                scrollBottom();
              } else if (ev.type === 'done_all') {
                msgContent.textContent = '';
              }
            } catch (_) {}
          }
        }
      } catch (e) {
        msgContent.textContent = '⚠ Error: ' + e.message;
      }
      scrollBottom();
      loadSessions();
      return;
    }

    let stepEls = null;

    try {
      const res = await fetch('/api/dispatch/stream', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ input: text }),
      });
      if (!res.ok) throw new Error('HTTP ' + res.status);

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buf = '';

      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buf += decoder.decode(value, { stream: true });
        const lines = buf.split('\n');
        buf = lines.pop() || '';
        for (const line of lines) {
          const raw = line.trim();
          if (!raw) continue;
          try {
            const ev = JSON.parse(raw);
            if (ev.type === 'plan') {
              msgContent.textContent = '';
              msgLabel.textContent = '📋 Plan';
              stepEls = addSteps(msgBody, ev.steps || []);
              scrollBottom();
            } else if (ev.type === 'thinking') {
              const idx = ev.step_id;
              if (idx && stepEls && stepEls[idx - 1]) {
                const prog = stepEls[idx - 1].querySelector('.step-progress');
                if (prog) {
                  prog.textContent = ev.message || '';
                  prog.className = 'step-progress active';
                }
                scrollBottom();
              }
            } else if (ev.type === 'step_result') {
              const idx = ev.result?.step?.id;
              if (idx && stepEls && stepEls[idx - 1]) {
                stepEls[idx - 1].className = 'plan-step done';
                const prog = stepEls[idx - 1].querySelector('.step-progress');
                if (prog) { prog.className = 'step-progress done'; prog.textContent = ''; }
              }
            } else if (ev.type === 'final') {
              finalText = ev.content || ev.output || '';
              msgLabel.textContent = '✅ Result';
              setMsgContent(msgLabel, msgContent, msgBody, stepEls, finalText);
              if (ev.preview_html) {
                showHtmlPreview(ev.preview_html);
                const sid = activeTabSessionId();
                maybeAutoSaveArtifact(ev.preview_html, sid);
              }
              scrollBottom();
            } else if (ev.type === 'error') {
              finalText = '⚠ ' + (ev.message || 'Unknown error');
              msgLabel.textContent = '⚠ Error';
              msgContent.textContent = finalText;
              scrollBottom();
            }
          } catch (_) {}
        }
      }
    } catch (err) {
      msgLabel.textContent = '⚠ Error';
      msgContent.textContent = err.message;
      scrollBottom();
    }

    if (!finalText) {
      try {
        const r2 = await fetch('/api/chat/simple', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ message: text }),
        });
        if (r2.ok) {
          const data = await r2.json();
          finalText = data.response || '';
        }
      } catch (_) {}
      if (finalText) {
        msgLabel.textContent = '💬 Reply';
        setMsgContent(msgLabel, msgContent, msgBody, stepEls, finalText);
        scrollBottom();
      }
    }

    const c = activeTabContainer();
    if (c) {
      const lastMsg = c.querySelector('.msg.assistant:last-child');
      if (lastMsg) {
        const textEl = lastMsg.querySelector('.text');
        if (textEl && (!textEl.textContent || textEl.textContent === '⏳' || textEl.textContent === '' || textEl.innerHTML.includes('thinking-dots'))) {
          textEl.textContent = finalText || '(done)';
        }
        const bodyEl = lastMsg.querySelector('.body');
        if (bodyEl && !bodyEl.textContent.trim()) {
          bodyEl.innerHTML = '<div class="text">' + (finalText || '(done)') + '</div>';
        }
      }
    }

    loadSessions();
  } finally {
    if (tabs[activeTabId]) tabs[activeTabId].busy = false;
    chatSend.disabled = false;
  }
}

modelSelect.addEventListener('change', function() {
  switchProvider(this.value);
});

agentSelect.addEventListener('change', function() {
  switchAgent(this.value);
});

document.getElementById('group-chat-btn').addEventListener('click', function(e) {
  groupChatMode = !groupChatMode;
  this.classList.toggle('active');
  document.getElementById('group-chat-info').style.display = groupChatMode ? 'block' : 'none';
  chatInput.placeholder = groupChatMode ? 'Ask all agents...' : 'Describe a task...';
  if (groupChatMode) {
    renderGroupChatPanel();
    document.getElementById('groupchat-panel').style.display = 'block';
  } else {
    document.getElementById('groupchat-panel').style.display = 'none';
  }
  e.stopPropagation();
});

// Close group chat panel when clicking outside
document.addEventListener('click', function(e) {
  const panel = document.getElementById('groupchat-panel');
  const btn = document.getElementById('group-chat-btn');
  if (panel.style.display === 'block' && !panel.contains(e.target) && e.target !== btn && !btn.contains(e.target)) {
    panel.style.display = 'none';
  }
});

async function renderGroupChatPanel() {
  const list = document.getElementById('groupchat-member-list');
  if (!list) return;
  try {
    const [agentsRes, gcRes] = await Promise.all([
      fetch('/api/agents'),
      fetch('/api/agents/groupchat/config'),
    ]);
    const agents = agentsRes.ok ? await agentsRes.json() : [];
    const gcAgents = gcRes.ok ? await gcRes.json() : [];
    list.innerHTML = '';
    if (agents.length === 0) {
      list.innerHTML = '<span style="font-size:11px;color:var(--text-muted)">No agents. Create in Settings → Agents</span>';
      return;
    }
    for (const a of agents) {
      const label = document.createElement('label');
      label.style.cssText = 'display:flex;align-items:center;gap:6px;padding:4px 6px;border-radius:3px;cursor:pointer;font-size:12px';
      label.innerHTML = `<input type="checkbox" ${gcAgents.includes(a.name) ? 'checked' : ''} style="accent-color:var(--accent)"> ${esc(a.name)}`;
      const cb = label.querySelector('input');
      cb.addEventListener('change', async function() {
        const idx = gcAgents.indexOf(a.name);
        if (this.checked && idx < 0) gcAgents.push(a.name);
        else if (!this.checked && idx >= 0) gcAgents.splice(idx, 1);
        await fetch('/api/agents/groupchat/config', {
          method: 'POST', headers: {'Content-Type': 'application/json'},
          body: JSON.stringify({agents: gcAgents}),
        });
      });
      list.appendChild(label);
    }
  } catch (_) {}
}

document.getElementById('tab-add-btn').addEventListener('click', function() {
  createTab('Chat ' + (Object.keys(tabs).length + 1));
  chatInput.focus();
});

chatSend.addEventListener('click', function() {
  sendMessage(chatInput.value);
});

chatInput.addEventListener('keydown', function(e) {
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault();
    sendMessage(chatInput.value);
  }
});

chatInput.addEventListener('input', function() { autoResize(this); });

document.getElementById('new-chat-btn').addEventListener('click', function() {
  activeWechatSession = null;
  createTab('Chat ' + (Object.keys(tabs).length + 1));
  chatInput.value = '';
  chatInput.focus();
});

document.querySelectorAll('.examples button, .gen-btn').forEach(btn => {
  btn.addEventListener('click', function() {
    const prompt = this.dataset.prompt;
    document.getElementById('chat-input').value = prompt;
    sendMessage(prompt);
  });
});

// ── Settings Modal ──

const modalOverlay = document.getElementById('modal-overlay');
const modalClose = document.getElementById('modal-close');
const modalTabs = document.querySelectorAll('#modal-tabs button');

document.getElementById('settings-btn').addEventListener('click', function() {
  modalOverlay.classList.add('open');
  renderProviders();
  renderSkills();
  renderAgents();
});

modalClose.addEventListener('click', () => { modalOverlay.classList.remove('open'); clearWeChatPoll(); });
modalOverlay.addEventListener('click', function(e) { if (e.target === this) { this.classList.remove('open'); clearWeChatPoll(); } });

function clearWeChatPoll() { if (wechatPollTimer) { clearInterval(wechatPollTimer); wechatPollTimer = null; } }

modalTabs.forEach(btn => {
  btn.addEventListener('click', function() {
    modalTabs.forEach(b => b.classList.remove('active'));
    this.classList.add('active');
    document.querySelectorAll('.tab-pane').forEach(p => p.classList.remove('active'));
    document.getElementById('tab-' + this.dataset.tab).classList.add('active');
  if (this.dataset.tab === 'providers') renderProviders();
  if (this.dataset.tab === 'skills') renderSkills();
  if (this.dataset.tab === 'agents') renderAgents();
  if (this.dataset.tab === 'wechat') pollWeChatQr();
  });
});

// ── Provider Management ──

async function renderProviders() {
  try {
    // Rebuild pane if missing (e.g. after back from models view)
    const pane = document.getElementById('tab-providers');
    if (!document.getElementById('provider-list')) {
      pane.innerHTML = `
        <div id="provider-list"></div>
        <div class="add-form">
          <input id="new-provider-name" placeholder="Name" />
          <input id="new-provider-key" placeholder="API Key" />
          <input id="new-provider-url" placeholder="Base URL" />
          <input id="new-provider-model" placeholder="Model" />
          <button id="add-provider-btn">+ Add</button>
        </div>`;
    }
    const res = await fetch('/api/providers');
    const data = await res.json();
    const providers = data.providers || [];
    const list = document.getElementById('provider-list');
    list.innerHTML = '';
    for (const p of providers) {
      const row = document.createElement('div');
      row.className = 'item-row';
      row.innerHTML = `<span class="name">${esc(p.name)}</span>
        <span class="detail">${esc(p.model)}</span>
        <span class="badge ${p.default ? 'default' : ''}">${p.default ? 'default' : ''}</span>
        <button class="models-btn" data-provider="${esc(p.name)}">Models</button>
        <button class="default-btn" data-provider="${esc(p.name)}">Set Default</button>
        <button class="danger" onclick="deleteProvider('${esc(p.name)}')">✕</button>`;
      list.appendChild(row);
      row.querySelector('.models-btn').addEventListener('click', function() {
        showModels(this.dataset.provider);
      });
      row.querySelector('.default-btn').addEventListener('click', async function() {
        await fetch('/api/providers/' + encodeURIComponent(this.dataset.provider), {
          method: 'PUT', headers: {'Content-Type': 'application/json'},
          body: JSON.stringify({default: true}),
        });
        renderProviders();
        loadProviders();
      });
    }
  } catch (_) {}
}

async function addProviderHandler() {
  const name = document.getElementById('new-provider-name')?.value.trim();
  const key = document.getElementById('new-provider-key')?.value.trim();
  const url = document.getElementById('new-provider-url')?.value.trim();
  const model = document.getElementById('new-provider-model')?.value.trim();
  if (!name || !key || !url || !model) return;
  await fetch('/api/providers', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({name, api_key: key, base_url: url, model}),
  });
  const nm = document.getElementById('new-provider-name'); if (nm) nm.value = '';
  const nk = document.getElementById('new-provider-key'); if (nk) nk.value = '';
  const nu = document.getElementById('new-provider-url'); if (nu) nu.value = '';
  const nmod = document.getElementById('new-provider-model'); if (nmod) nmod.value = '';
  renderProviders();
  loadProviders();
}

async function deleteProvider(name) {
  if (!confirm('Delete provider "' + name + '"?')) return;
  await fetch('/api/providers/' + encodeURIComponent(name), {method: 'DELETE'});
  renderProviders();
  loadProviders();
}

async function addModelHandler() {
  const btn = document.getElementById('add-model-btn');
  const providerName = btn?.dataset?.provider;
  if (!providerName) return;
  const model = document.getElementById('new-model-name')?.value.trim();
  if (!model) return;
  await fetch('/api/providers/' + encodeURIComponent(providerName) + '/models', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({model}),
  });
  const inp = document.getElementById('new-model-name'); if (inp) inp.value = '';
  showModels(providerName);
  loadProviders();
}

// ── Model Management ──

async function showModels(providerName) {
  const pane = document.getElementById('tab-providers');
  pane.innerHTML = `<div style="margin-bottom:12px"><button id="back-providers" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:4px 12px;border-radius:4px;cursor:pointer;font-size:12px">← Back to providers</button></div>
    <h3 style="margin-bottom:8px">Models for ${esc(providerName)}</h3>
    <div id="model-list" class="model-list"></div>
    <div class="add-form" style="margin-top:12px">
      <input id="new-model-name" placeholder="Model ID (e.g. gpt-4o)" />
      <button id="add-model-btn">+ Add</button>
    </div>`;
  document.getElementById('back-providers').addEventListener('click', () => {
    renderProviders();
  });
  document.getElementById('add-model-btn').dataset.provider = providerName;
  await renderModels(providerName);
}

async function renderModels(providerName) {
  try {
    const res = await fetch('/api/providers');
    const data = await res.json();
    const p = data.providers.find(x => x.name === providerName);
    if (!p) return;
    const list = document.getElementById('model-list');
    list.innerHTML = '';
    // Fetch models from providers.json via provider list (we don't have a dedicated endpoint yet)
    list.innerHTML = `<span style="color:var(--text-dim);font-size:12px">Active: ${esc(p.model)}</span><br><br>`;
    // Use the available models from the provider detail
    // For now show the active model with ability to switch
    const modelRes = await fetch('/api/providers');
    const modelData = await modelRes.json();
    const provider = modelData.providers.find(x => x.name === providerName);
    if (provider) {
      // show all models that have been added
      const models = [provider.model]; // at minimum show the active model
      for (const m of models) {
        const chip = document.createElement('span');
        chip.className = 'model-chip' + (m === provider.model ? ' active' : '');
        chip.innerHTML = `${esc(m)} <span class="del" onclick="removeModel('${esc(providerName)}','${esc(m)}')">✕</span>`;
        list.appendChild(chip);
      }
    }
  } catch (_) {}
}

async function removeModel(providerName, model) {
  await fetch('/api/providers/' + encodeURIComponent(providerName) + '/models/remove', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({model}),
  });
  showModels(providerName);
  loadProviders();
}

async function activateModel(providerName, model) {
  await fetch('/api/providers/' + encodeURIComponent(providerName) + '/models/activate', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({model}),
  });
  showModels(providerName);
  loadProviders();
}

// ── Skill Management ──

async function renderSkills() {
  try {
    // Rebuild tab pane structure if missing (e.g. after Marketplace)
    let pane = document.getElementById('tab-skills');
    if (!document.getElementById('skill-list')) {
      pane.innerHTML = `<div id="skill-list"></div>
        <div class="add-form">
          <input id="new-skill-name" placeholder="Skill name" />
          <input id="new-skill-desc" placeholder="Description" />
          <button id="add-skill-btn">+ Add</button>
        </div>`;
      document.getElementById('add-skill-btn').addEventListener('click', addSkillHandler);
    }

    const res = await fetch('/api/skills');
    const skills = await res.json();
    const list = document.getElementById('skill-list');
    list.innerHTML = '';

    // Marketplace button
    const headerRow = document.createElement('div');
    headerRow.style.cssText = 'display:flex;justify-content:space-between;align-items:center;margin-bottom:12px';
    headerRow.innerHTML = `<span style="font-weight:600;font-size:13px">Installed (${skills.length})</span>
      <button id="marketplace-btn" style="background:none;border:1px solid var(--border);color:var(--accent);padding:4px 12px;border-radius:4px;cursor:pointer;font-size:12px;font-family:var(--font)">🔍 Marketplace</button>`;
    list.appendChild(headerRow);

    document.getElementById('marketplace-btn').addEventListener('click', showMarketplace);

    for (const s of skills) {
      const row = document.createElement('div');
      row.className = 'item-row';
      row.innerHTML = `<span class="name">${esc(s.name)}</span>
        <span class="detail">${esc(s.description ? s.description.slice(0, 50) : '')}</span>
        <span class="badge ${s.default ? 'default' : ''}">${s.default ? 'default' : ''}</span>
        <button class="default-btn" data-skill="${esc(s.name)}">Set Default</button>
        <button class="danger" onclick="deleteSkill('${esc(s.name)}')">✕</button>`;
      list.appendChild(row);
      row.querySelector('.default-btn').addEventListener('click', async function() {
        await fetch('/api/skills/' + encodeURIComponent(this.dataset.skill) + '/default', {method: 'POST'});
        renderSkills();
      });
    }
  } catch (_) {}
}

async function addSkillHandler() {
  const name = document.getElementById('new-skill-name').value.trim();
  const description = document.getElementById('new-skill-desc').value.trim();
  if (!name) return;
  await fetch('/api/skills', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({name, description, instructions: 'Perform ' + description, tools: []}),
  });
  document.getElementById('new-skill-name').value = '';
  document.getElementById('new-skill-desc').value = '';
  renderSkills();
  loadAgents();
}

async function addAgentHandler() {
  const name = document.getElementById('new-agent-name').value.trim();
  const description = document.getElementById('new-agent-desc').value.trim();
  if (!name) return;
  await addAgent(name, description);
  document.getElementById('new-agent-name').value = '';
  document.getElementById('new-agent-desc').value = '';
}

// ── Skill Marketplace ──

async function showMarketplace() {
  const pane = document.getElementById('tab-skills');
  pane.innerHTML = `
    <div style="margin-bottom:12px">
      <button id="back-skills" class="back-btn" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:4px 12px;border-radius:6px;cursor:pointer;font-size:12px;font-family:var(--font)">← Back to skills</button>
    </div>
    <h3 style="margin-bottom:4px;font-size:16px">🧩 Skill Marketplace</h3>
    <p style="color:var(--text-dim);font-size:12px;margin-bottom:16px">Browse curated skills, search all sources, or import your own.</p>

    <div class="section-box">
      <div class="section-title">⭐ Curated Skills</div>
      <p style="font-size:11px;color:var(--text-dim);margin-bottom:10px">Pre-built skills with expert instructions — install instantly, no network needed.</p>
      <div id="curated-list" class="chip-grid"></div>
    </div>

    <div class="section-box">
      <div class="section-title">🔍 Search All Sources</div>
      <div class="add-form" style="margin-bottom:0">
        <input id="search-query" placeholder="Search curated + GitHub + installed..." style="flex:3" />
        <button id="search-btn">Search</button>
      </div>
      <div id="marketplace-results"></div>
    </div>

    <hr class="section-divider">

    <div style="display:flex;gap:16px;flex-wrap:wrap">
      <div style="flex:1;min-width:200px">
        <p style="color:var(--text-dim);font-size:11px;margin-bottom:6px">Install by name:</p>
        <div class="add-form">
          <input id="install-name" placeholder="e.g. code-review" style="flex:2" />
          <button id="install-name-btn">Install</button>
        </div>
      </div>
      <div style="flex:2;min-width:250px">
        <p style="color:var(--text-dim);font-size:11px;margin-bottom:6px">Import from URL:</p>
        <div class="add-form">
          <input id="import-url" placeholder="https://raw.githubusercontent.com/.../skill.json" style="flex:3" />
          <button id="import-btn">Import</button>
        </div>
      </div>
    </div>`;

  document.getElementById('back-skills').addEventListener('click', () => renderSkills());

  // Show curated skills with install status
  const curatedNames = ['ui-designer','code-review','web-dev','data-science','python-dev','git-workflow','docker-ops','debug','refactor','document','test-writer','security-audit','shell-master'];
  const installed = await getInstalledSkillNames();
  const curatedList = document.getElementById('curated-list');
  for (const name of curatedNames) {
    const chip = document.createElement('span');
    const isInstalled = installed.includes(name);
    chip.className = 'chip' + (isInstalled ? ' installed' : '');
    chip.innerHTML = isInstalled ? name : `${name} <span class="install-hint">+</span>`;
    if (!isInstalled) {
      chip.addEventListener('click', async () => {
        chip.innerHTML = '⏳';
        chip.style.cursor = 'wait';
        await installNamedSkill(name);
        chip.className = 'chip installed';
        chip.innerHTML = name;
        renderSkills();
      });
    }
    curatedList.appendChild(chip);
  }

  // Search
  document.getElementById('search-btn').addEventListener('click', async () => {
    const query = document.getElementById('search-query').value.trim();
    if (!query) return;
    const resultsDiv = document.getElementById('marketplace-results');
    resultsDiv.innerHTML = '<p style="color:var(--text-dim);font-size:12px;padding:8px 0">Searching...</p>';
    try {
      const res = await fetch('/api/skills/search', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({query}),
      });
      const results = await res.json();
      if (results.length === 0) {
        resultsDiv.innerHTML = '<p style="color:var(--text-dim);font-size:12px;padding:8px 0">No skills found. Try a different query.</p>';
        return;
      }
      resultsDiv.innerHTML = `<p style="color:var(--text-dim);font-size:11px;padding:6px 0">${results.length} result(s)</p>`;
      for (const r of results) {
        const row = document.createElement('div');
        row.className = 'result-item';
        const isInstalled = r.source.includes('installed') || installed.includes(r.name);
        row.innerHTML = `<span class="r-name">${esc(r.name)}</span>
          <span class="r-source">${esc(r.source.slice(0, 20))}</span>
          <span class="r-desc">${esc(r.description || '')}</span>`;
        if (isInstalled) {
          row.innerHTML += `<span class="r-installed">Installed</span>`;
        } else if (r.url) {
          row.innerHTML += `<button data-url="${esc(r.url)}">Install</button>`;
        }
        resultsDiv.appendChild(row);
        const btn = row.querySelector('button');
        if (btn) {
          btn.addEventListener('click', async function() {
            this.textContent = '...';
            this.disabled = true;
            await importSkillUrl(this.dataset.url);
            this.textContent = '✓';
            this.style.borderColor = 'var(--green)';
            this.style.color = 'var(--green)';
            renderSkills();
          });
        }
      }
    } catch (_) {
      resultsDiv.innerHTML = '<p style="color:var(--red);font-size:12px;padding:8px 0">Search failed.</p>';
    }
  });

  // Install by name
  document.getElementById('install-name-btn').addEventListener('click', async function() {
    const name = document.getElementById('install-name').value.trim();
    if (!name) return;
    this.textContent = '⏳';
    this.disabled = true;
    await installNamedSkill(name);
    this.textContent = 'Install';
    this.disabled = false;
    document.getElementById('install-name').value = '';
    showMarketplace();
  });

  // Import URL
  document.getElementById('import-btn').addEventListener('click', async function() {
    const url = document.getElementById('import-url').value.trim();
    if (!url) return;
    this.textContent = '⏳';
    this.disabled = true;
    await importSkillUrl(url);
    this.textContent = 'Import';
    this.disabled = false;
    document.getElementById('import-url').value = '';
    showMarketplace();
  });
}

async function getInstalledSkillNames() {
  try {
    const res = await fetch('/api/skills');
    const skills = await res.json();
    return skills.map(s => s.name);
  } catch (_) { return []; }
}

async function installNamedSkill(name) {
  try {
    const res = await fetch('/api/skills/install', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({name}),
    });
    const data = await res.json();
    if (data.ok) {
      showMarketplace();
      renderSkills();
    } else {
      alert('Install failed: ' + (data.error || 'unknown error'));
    }
  } catch (_) {
    alert('Install failed: network error');
  }
}

async function importSkillUrl(url) {
  try {
    const res = await fetch('/api/skills/import', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({url}),
    });
    const data = await res.json();
    if (data.ok && data.skill) {
      showMarketplace();
      renderSkills();
    } else {
      alert('Import failed: ' + (data.error || 'unknown error'));
    }
  } catch (_) {
    alert('Import failed: network error');
  }
}

document.addEventListener('click', function(e) {
  if (e.target.id === 'add-skill-btn') addSkillHandler();
  if (e.target.id === 'add-agent-btn') addAgentHandler();
  if (e.target.id === 'add-provider-btn') addProviderHandler();
  if (e.target.id === 'add-model-btn') addModelHandler();
});

async function deleteSkill(name) {
  if (!confirm('Delete skill "' + name + '"?')) return;
  await fetch('/api/skills/' + encodeURIComponent(name), {method: 'DELETE'});
  renderSkills();
}

function esc(s) { return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }

// ── WeChat ──

let wechatPollTimer = null;

async function pollWeChatQr() {
  const qrImg = document.getElementById('qr-image');
  const qrLoading = document.getElementById('qr-loading');
  const statusEl = document.getElementById('wechat-status');
  if (!qrImg) return;

  if (wechatPollTimer) clearInterval(wechatPollTimer);

  async function fetchQr() {
    try {
      const res = await fetch('/api/wechat/qr');
      if (!res.ok) { statusEl.textContent = 'WeChat gateway not available (start with --wechat)'; return; }
      const data = await res.json();
      if (data.connected) {
        statusEl.textContent = '✅ Connected as ' + data.user;
        qrLoading.style.display = 'none';
        qrImg.style.display = 'none';
        document.getElementById('qr-refresh').style.display = 'none';
        // Show disconnect button
        let disconnectBtn = document.getElementById('wechat-disconnect');
        if (disconnectBtn) disconnectBtn.style.display = 'inline-block';
        // Show chat link after connected
        let chatLink = document.getElementById('wechat-chat-link');
        if (!chatLink) {
          chatLink = document.createElement('div');
          chatLink.id = 'wechat-chat-link';
          chatLink.style.cssText = 'margin-top:16px';
          chatLink.innerHTML = '<a href="#" style="color:var(--accent);text-decoration:none;font-size:13px" onclick="document.querySelector(\'.session-item:first-child\').click();return false">📋 View conversation →</a>';
          document.getElementById('wechat-status').after(chatLink);
        }
        if (wechatPollTimer) { clearInterval(wechatPollTimer); wechatPollTimer = null; }
        return;
      } else {
        // Hide disconnect button when not connected
        let disconnectBtn = document.getElementById('wechat-disconnect');
        if (disconnectBtn) disconnectBtn.style.display = 'none';
      }
      if (data.qrcode_url) {
        qrLoading.style.display = 'none';
        qrImg.style.display = 'inline';
        qrImg.src = 'https://api.qrserver.com/v1/create-qr-code/?size=250x250&data=' + encodeURIComponent(data.qrcode_url);
        const labels = {wait: 'Waiting for scan...', scanned: 'Scanned! Confirm in WeChat...', init: 'Getting QR code...', expired: 'QR expired — tap Refresh'};
        statusEl.textContent = '📱 ' + (labels[data.status] || data.status);
        document.getElementById('qr-refresh').style.display = 'block';
      } else {
        qrLoading.style.display = 'block';
        qrLoading.textContent = 'Waiting for WeChat gateway...';
        qrImg.style.display = 'none';
        statusEl.textContent = 'Starting gateway...';
      }
    } catch (_) {
      statusEl.textContent = 'WeChat gateway not available';
    }
  }

  await fetchQr();
  wechatPollTimer = setInterval(fetchQr, 3000);
}

// ── WeChat Disconnect ──

document.addEventListener('click', async function(e) {
  if (e.target && e.target.id === 'wechat-disconnect') {
    if (!confirm('Disconnect WeChat? You will need to scan the QR code again.')) return;
    try {
      await fetch('/api/wechat/disconnect', { method: 'POST' });
      // Re-show QR polling
      const qrImg = document.getElementById('qr-image');
      const qrLoading = document.getElementById('qr-loading');
      const statusEl = document.getElementById('wechat-status');
      if (qrLoading) { qrLoading.style.display = 'block'; qrLoading.textContent = 'Disconnected. Getting new QR code...'; }
      if (qrImg) qrImg.style.display = 'none';
      if (statusEl) statusEl.textContent = '';
      document.getElementById('wechat-disconnect').style.display = 'none';
      pollWeChatQr();
    } catch {
      alert('Failed to disconnect');
    }
  }
  if (e.target && e.target.id === 'qr-refresh') {
    try {
      const res = await fetch('/api/wechat/refresh-qr', { method: 'POST' });
      const data = await res.json();
      if (data.ok && data.qrcode_url) {
        const qrImg = document.getElementById('qr-image');
        qrImg.src = 'https://api.qrserver.com/v1/create-qr-code/?size=250x250&data=' + encodeURIComponent(data.qrcode_url);
      }
    } catch {
      alert('Failed to refresh QR code');
    }
  }
});

// ── HTML Preview ──

function hasHtmlContent(text) {
  if (/```html[\s\S]*?```/i.test(text)) return true;
  if (/<(html[\s>]|!DOCTYPE\s+html|head[\s>]|body[\s>])/i.test(text)) return true;
  return false;
}

function extractHtml(text) {
  const m = text.match(/```html\s*([\s\S]*?)```/i);
  if (m) return m[1].trim();
  const htmlMatch = text.match(/(<!DOCTYPE\s+html[\s\S]*?<\/html>)/i);
  if (htmlMatch) return htmlMatch[1].trim();
  const rawMatch = text.match(/(<html[\s>][\s\S]*?<\/html>)/i);
  if (rawMatch) return rawMatch[1].trim();
  return text;
}

function addHtmlPreviewBtn(container, text) {
  const html = extractHtml(text);
  if (!hasHtmlContent(text)) return;
  showHtmlPreview(html);
}

function addHtmlPreviewButton(container, text) {
  const html = extractHtml(text);
  if (!hasHtmlContent(text)) return;
  if (container.querySelector('.html-preview-btn')) return;
  const btn = document.createElement('button');
  btn.className = 'html-preview-btn';
  btn.textContent = '▸ Preview';
  btn.addEventListener('click', () => showHtmlPreview(html));
  container.appendChild(btn);
}



// ── Navigation: Chat ↔ Projects ──

document.getElementById('projects-btn').addEventListener('click', function() {
  const chat = document.getElementById('chat-area');
  const projects = document.getElementById('projects-area');
  if (projects.style.display !== 'flex') {
    chat.style.display = 'none';
    projects.style.display = 'flex';
    document.getElementById('content-area').style.flex = '1';
    renderProjectsPage();
  } else {
    projects.style.display = 'none';
    chat.style.display = 'flex';
  }
});

document.getElementById('projects-back-to-chat').addEventListener('click', function() {
  document.getElementById('projects-area').style.display = 'none';
  document.getElementById('chat-area').style.display = 'flex';
});

// ── Projects Page ──

function showProjectsPage() {
  document.getElementById('chat-area').style.display = 'none';
  document.getElementById('projects-area').style.display = 'flex';
  renderProjectsPage();
}

async function renderProjectsPage() {
  const view = document.getElementById('projects-view');
  view.innerHTML = '<p style="color:var(--text-dim);font-size:12px">Loading...</p>';
  try {
    const res = await fetch('/api/projects');
    const projects = await res.json();
    let html = '<div style="margin-bottom:14px"><div class="add-form" style="margin-bottom:0">';
    html += '<input id="new-project-name" placeholder="Project name" style="flex:1" />';
    html += '<input id="new-project-desc" placeholder="Description" style="flex:2" />';
    html += '<button id="add-project-btn">+ Create</button></div></div>';
    if (projects.length === 0) {
      html += '<p style="color:var(--text-dim);font-size:12px">No projects yet. Create one above, then save HTML from the preview panel.</p>';
    } else {
      html += '<div style="font-size:11px;color:var(--text-muted);margin-bottom:6px">' + projects.length + ' project(s)</div>';
      for (const p of projects) {
        html += '<div class="item-row">';
        html += '<span class="name">' + esc(p.name) + '</span>';
        html += '<span class="detail">' + esc(p.description) + '</span>';
        html += '<button class="open-project-btn" data-project="' + esc(p.name) + '">Open</button>';
        html += '<button class="danger" onclick="deleteProject(\'' + esc(p.name) + '\')">✕</button>';
        html += '</div>';
      }
    }
    view.innerHTML = html;

    document.getElementById('add-project-btn').addEventListener('click', async function() {
      const name = document.getElementById('new-project-name').value.trim();
      const desc = document.getElementById('new-project-desc').value.trim();
      if (!name) return;
      await fetch('/api/projects', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({name, description: desc}),
      });
      document.getElementById('new-project-name').value = '';
      document.getElementById('new-project-desc').value = '';
      renderProjectsPage();
    });

    document.querySelectorAll('.open-project-btn').forEach(btn => {
      btn.addEventListener('click', function() { openProjectPage(this.dataset.project); });
    });
  } catch (_) {
    view.innerHTML = '<p style="color:var(--red);font-size:12px">Failed to load projects</p>';
  }
}

async function deleteProject(name) {
  if (!confirm('Delete project "' + name + '"?')) return;
  await fetch('/api/projects/' + encodeURIComponent(name), { method: 'DELETE' });
  renderProjectsPage();
}

async function openProjectPage(name) {
  const view = document.getElementById('projects-view');

  // Load configs first
  let githubConfig = null;
  try {
    const pr = await fetch('/api/projects/' + encodeURIComponent(name));
    const pd = await pr.json();
    if (pd.ok && pd.project && pd.project.github) githubConfig = pd.project.github;
  } catch (_) {}

  let ghToken = '', ghRepo = '', ghBranch = 'main', ghClientId = '';
  try {
    const gr = await fetch('/api/github/config');
    const gd = await gr.json();
    if (gd.ok && gd.config) {
      ghToken = gd.config.token || '';
      ghRepo = gd.config.default_repo || '';
      ghBranch = gd.config.default_branch || 'main';
      ghClientId = gd.config.client_id || '';
    }
  } catch (_) {}

  let sbUrl = '', sbKey = '', sbSvcKey = '', sbClientId = '';
  try {
    const sr = await fetch('/api/supabase/config');
    const sd = await sr.json();
    if (sd.ok && sd.config) {
      sbUrl = sd.config.url || '';
      sbKey = sd.config.anon_key || '';
      sbSvcKey = sd.config.service_key || '';
      sbClientId = sd.config.client_id || '';
    }
  } catch (_) {}

  // Build HTML once — no innerHTML += after this
  let html = '';
  html += '<div style="margin-bottom:10px"><button id="back-projects-btn" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:3px 12px;border-radius:var(--radius);cursor:pointer;font-size:11px">← All Projects</button></div>';
  html += '<h3 style="margin-bottom:6px;font-size:14px">' + esc(name) + '</h3>';
  html += '<div id="project-files-list"><p style="color:var(--text-dim);font-size:11px">Loading...</p></div>';

  // GitHub section
  html += '<div class="section-box" style="margin-top:10px">';
  html += '<div class="section-title">GitHub</div>';
  html += '<div style="display:flex;gap:6px;flex-wrap:wrap;margin-bottom:6px;align-items:center">';
  html += '<button id="gh-connect-btn" style="background:var(--accent);border:none;color:#fff;padding:6px 16px;border-radius:var(--radius);cursor:pointer;font-size:12px">🔗 Connect GitHub</button>';
  html += '<span id="gh-connect-status" style="font-size:11px;color:' + (ghToken ? 'var(--green)' : 'var(--text-dim)') + '">' + (ghToken ? '✓ Connected' : 'Not connected') + '</span>';
  html += '</div>';
  html += '<div class="add-form" style="margin-bottom:0">';
  html += '<input id="gh-repo" placeholder="default owner/repo" value="' + esc(ghRepo) + '" style="flex:2" />';
  html += '<input id="gh-branch" placeholder="branch" value="' + esc(ghBranch) + '" style="flex:1" />';
  html += '<button id="gh-create-repo" style="background:none;border:1px solid var(--border);color:var(--accent);padding:4px 10px;border-radius:var(--radius);cursor:pointer;font-size:10px">+ Create Repo</button>';
  html += '</div></div>';

  // Supabase section
  html += '<div class="section-box" style="margin-top:6px">';
  html += '<div class="section-title">Supabase</div>';
  html += '<div style="display:flex;gap:6px;flex-wrap:wrap;margin-bottom:6px;align-items:center">';
  html += '<button id="sb-connect-btn" style="background:var(--accent);border:none;color:#fff;padding:6px 16px;border-radius:var(--radius);cursor:pointer;font-size:12px">🔗 Connect Supabase</button>';
  html += '<span id="sb-conn-status" style="font-size:11px;color:' + (sbUrl && sbKey && sbSvcKey ? 'var(--green)' : sbUrl ? 'var(--orange)' : 'var(--text-dim)') + '">' + (sbUrl && sbKey && sbSvcKey ? '✓ Full config' : sbUrl ? '⚠ Missing API keys' : 'Not configured') + '</span>';
  html += '</div>';
  html += '<details><summary style="font-size:10px;color:var(--text-muted);cursor:pointer">Manual config</summary>';
  html += '<div class="add-form" style="margin:4px 0">';
  html += '<input id="sb-url" placeholder="https://project.supabase.co" value="' + esc(sbUrl) + '" style="flex:2" />';
  html += '<input id="sb-key" placeholder="anon key (public)" value="' + esc(sbKey) + '" style="flex:2" />';
  html += '<input id="sb-svc-key" placeholder="service_role key (for table setup)" type="password" value="' + esc(sbSvcKey) + '" style="flex:2" />';
  html += '<button id="sb-save-btn">Save</button>';
  html += '</div></details>';
  html += '<div style="display:flex;gap:4px;margin-top:6px;flex-wrap:wrap">';
  html += '<button id="sb-setup-table" style="background:none;border:1px solid var(--border);color:var(--accent);padding:3px 10px;border-radius:var(--radius);cursor:pointer;font-size:10px">🗄 Setup Table</button>';
  html += '<button id="sb-sync-up" style="background:none;border:1px solid var(--border);color:var(--accent);padding:3px 10px;border-radius:var(--radius);cursor:pointer;font-size:10px">⬆ Sync Up</button>';
  html += '<button id="sb-sync-down" style="background:none;border:1px solid var(--border);color:var(--accent);padding:3px 10px;border-radius:var(--radius);cursor:pointer;font-size:10px">⬇ Sync Down</button>';
  html += '<span id="sb-status" style="font-size:10px;color:var(--text-muted);line-height:26px"></span>';
  html += '</div></div>';

  view.innerHTML = html;

  // Register ALL event listeners once — no innerHTML after this point
  document.getElementById('back-projects-btn').addEventListener('click', renderProjectsPage);

  document.getElementById('gh-connect-btn').addEventListener('click', async function() {
    const status = document.getElementById('gh-connect-status');

    if (ghToken) {
      status.textContent = '✓ Already connected';
      status.style.color = 'var(--green)';
      return;
    }

    if (!ghClientId) {
      const cid = prompt('Enter your GitHub OAuth App Client ID');
      if (!cid) return;
      ghClientId = cid.trim();
      const secret = prompt('Enter your GitHub OAuth App Client Secret');
      if (!secret) { ghClientId = ''; return; }
      await fetch('/api/github/config', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({token: '', client_id: ghClientId, client_secret: secret, default_repo: '', default_branch: 'main'}),
      });
    }

    status.textContent = 'Opening GitHub authorization...';
    status.style.color = 'var(--accent)';

    const redirectUri = window.location.origin + '/api/github/oauth/callback';
    const url = 'https://github.com/login/oauth/authorize?client_id=' + encodeURIComponent(ghClientId) + '&redirect_uri=' + encodeURIComponent(redirectUri) + '&scope=repo';
    window.location.href = url;
  });

  document.getElementById('gh-create-repo').addEventListener('click', async function() {
    const inp = prompt('Repository name (will be created under your account):');
    if (!inp) return;
    const r = await fetch('/api/github/create-repo', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({name: inp}),
    });
    const d = await r.json();
    document.getElementById('gh-repo').value = inp;
    alert(d.message || d.error || 'Done');
  });

  document.getElementById('sb-connect-btn').addEventListener('click', async function() {
    const status = document.getElementById('sb-conn-status');

    if (sbUrl && sbKey && sbSvcKey) {
      status.textContent = '✓ Fully configured';
      status.style.color = 'var(--green)';
      return;
    }

    if (!sbClientId) {
      const cid = prompt('Enter your Supabase OAuth App Client ID\n(Create at supabase.com → Org Settings → OAuth Apps)');
      if (!cid) return;
      sbClientId = cid.trim();
      const secret = prompt('Enter your Supabase OAuth App Client Secret');
      if (!secret) { sbClientId = ''; return; }
      await fetch('/api/supabase/config', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({url: sbUrl, anon_key: sbKey, service_key: sbSvcKey, client_id: sbClientId, client_secret: secret}),
      });
    }

    status.textContent = 'Opening Supabase authorization...';
    status.style.color = 'var(--accent)';

    const redirectUri = window.location.origin + '/api/supabase/oauth/callback';
    const url = 'https://api.supabase.com/v1/oauth/authorize?client_id=' + encodeURIComponent(sbClientId) + '&redirect_uri=' + encodeURIComponent(redirectUri) + '&response_type=code&scope=all';
    window.location.href = url;
  });

  document.getElementById('sb-save-btn').addEventListener('click', async function() {
    const url = document.getElementById('sb-url').value.trim();
    const key = document.getElementById('sb-key').value.trim();
    const svc = document.getElementById('sb-svc-key').value.trim();
    if (!url) return;
    await fetch('/api/supabase/config', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({url, anon_key: key, service_key: svc}),
    });
    alert('Supabase config saved');
    document.getElementById('sb-conn-status').textContent = url ? '✓ Configured' : 'Not configured';
  });

  document.getElementById('sb-setup-table').addEventListener('click', async function() {
    const status = document.getElementById('sb-status');
    status.textContent = 'Setting up...';
    const r = await fetch('/api/supabase/setup-table', {method: 'POST'});
    const d = await r.json();
    status.textContent = d.message || d.error || 'Done';
  });

  document.getElementById('sb-sync-up').addEventListener('click', async function() {
    const status = document.getElementById('sb-status');
    status.textContent = 'Syncing up...';
    const r = await fetch('/api/supabase/sync', {method: 'POST', body: JSON.stringify({dir: 'up'}), headers: {'Content-Type': 'application/json'}});
    const d = await r.json();
    status.textContent = d.message || d.error || 'Done';
  });

  document.getElementById('sb-sync-down').addEventListener('click', async function() {
    const status = document.getElementById('sb-status');
    status.textContent = 'Syncing down...';
    const r = await fetch('/api/supabase/sync', {method: 'POST', body: JSON.stringify({dir: 'down'}), headers: {'Content-Type': 'application/json'}});
    const d = await r.json();
    status.textContent = d.message || d.error || 'Done';
  });

  // Load files
  const filesDiv = document.getElementById('project-files-list');
  try {
    const res = await fetch('/api/projects/' + encodeURIComponent(name) + '/files');
    const d = await res.json();
    if (d.ok && d.files) {
      filesDiv.innerHTML = '';
      for (const file of d.files) {
        const item = document.createElement('div');
        item.style.cssText = 'display:flex;align-items:center;justify-content:space-between;padding:4px 8px;border:1px solid var(--border);border-radius:var(--radius);margin-bottom:4px';
        item.innerHTML = '<span>' + esc(file.name) + '</span>';
        const btn = document.createElement('button');
        btn.textContent = 'Edit';
        btn.style.cssText = 'background:var(--accent);border:none;color:#fff;padding:2px 12px;border-radius:var(--radius);cursor:pointer;font-size:11px';
        btn.addEventListener('click', function() { startChat('/project ' + name + '/' + file.name); });
        item.appendChild(btn);
        filesDiv.appendChild(item);
      }
    } else {
      filesDiv.innerHTML = '<p style="color:var(--text-dim);font-size:11px">No files yet</p>';
    }
  } catch (_) {
    filesDiv.innerHTML = '<p style="color:var(--red);font-size:11px">Failed to load files</p>';
  }
}

async function showFileVersions(project, fname) {
  const view = document.getElementById('projects-view');
  view.innerHTML = '<div style="margin-bottom:10px"><button id="back-file-btn" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:3px 12px;border-radius:var(--radius);cursor:pointer;font-size:11px">← ' + esc(project) + '</button></div>';
  view.innerHTML += '<h4 style="margin-bottom:6px;font-size:13px">' + esc(project) + '/' + esc(fname) + '</h4>';
  view.innerHTML += '<div style="display:flex;gap:4px;margin-bottom:8px;flex-wrap:wrap">';
  view.innerHTML += '<input id="gh-repo-input" placeholder="owner/repo" style="background:var(--surface);border:1px solid var(--border);color:var(--text);border-radius:var(--radius);padding:3px 8px;font-size:10px;width:140px" />';
  view.innerHTML += '<input id="gh-branch-input" placeholder="branch" value="main" style="background:var(--surface);border:1px solid var(--border);color:var(--text);border-radius:var(--radius);padding:3px 8px;font-size:10px;width:70px" />';
  view.innerHTML += '<button id="gh-push-btn" style="background:none;border:1px solid var(--border);color:var(--accent);padding:3px 10px;border-radius:var(--radius);cursor:pointer;font-size:10px">⬆ Push</button>';
  view.innerHTML += '<button id="gh-pull-btn" style="background:none;border:1px solid var(--border);color:var(--accent);padding:3px 10px;border-radius:var(--radius);cursor:pointer;font-size:10px">⬇ Pull</button>';
  view.innerHTML += '<span id="gh-status" style="font-size:10px;color:var(--text-muted);margin-left:2px;line-height:24px"></span>';
  view.innerHTML += '</div>';
  view.innerHTML += '<div id="versions-list"></div>';

  document.getElementById('back-file-btn').addEventListener('click', function() { openProjectPage(project); });

  // Load default repo/branch into inputs
  fetch('/api/github/config').then(r=>r.json()).then(d=>{
    if (d.ok && d.config) {
      if (d.config.default_repo) document.getElementById('gh-repo-input').value = d.config.default_repo;
      if (d.config.default_branch) document.getElementById('gh-branch-input').value = d.config.default_branch;
    }
  }).catch(()=>{});

  document.getElementById('gh-push-btn').addEventListener('click', async function() {
    const repo = document.getElementById('gh-repo-input').value.trim();
    const branch = document.getElementById('gh-branch-input').value.trim() || 'main';
    const s = document.getElementById('gh-status');
    if (!repo) { s.textContent = 'Enter owner/repo'; return; }
    s.textContent = 'Pushing...';
    const r = await fetch('/api/github/push', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({repo, branch, file: fname, project}),
    });
    const d = await r.json();
    s.textContent = d.message || d.error || 'Done';
  });

  document.getElementById('gh-pull-btn').addEventListener('click', async function() {
    const repo = document.getElementById('gh-repo-input').value.trim();
    const branch = document.getElementById('gh-branch-input').value.trim() || 'main';
    const s = document.getElementById('gh-status');
    if (!repo) { s.textContent = 'Enter owner/repo'; return; }
    s.textContent = 'Pulling...';
    const r = await fetch('/api/github/pull', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({repo, branch, file: fname, project, summary: 'pulled from GitHub'}),
    });
    const d = await r.json();
    s.textContent = d.ok ? 'Pulled' + (d.version ? ' v' + d.version.version : '') : (d.error || 'Error');
    if (d.ok) showFileVersions(project, fname);
  });

  const vdiv = document.getElementById('versions-list');
  vdiv.innerHTML = '<p style="color:var(--text-dim);font-size:11px">Loading...</p>';
  try {
    const res = await fetch('/api/projects/' + encodeURIComponent(project) + '/files');
    const data = await res.json();
    vdiv.innerHTML = '';
    if (!data.ok || !data.files) return;
    const fm = data.files.find(f => f.name === fname);
    if (!fm || !fm.versions) return;
    for (const v of fm.versions.slice().reverse()) {
      const row = document.createElement('div');
      row.className = 'item-row';
      const ts = v.created_at.slice(0,19).replace('T',' ');
      row.innerHTML = '<span class="name">v' + v.version + '</span>';
      row.innerHTML += '<span class="detail">' + ts + (v.summary ? ' · ' + esc(v.summary) : '') + '</span>';
      row.innerHTML += '<button class="view-ver-btn" data-project="' + esc(project) + '" data-file="' + esc(fname) + '" data-version="' + v.version + '">View</button>';
      vdiv.appendChild(row);
    }
    document.querySelectorAll('.view-ver-btn').forEach(btn => {
      btn.addEventListener('click', async function() {
        const vr = await fetch('/api/projects/' + encodeURIComponent(this.dataset.project) + '/files/' + encodeURIComponent(this.dataset.file) + '/versions/' + this.dataset.version);
        const vd = await vr.json();
        if (vd.ok) {
          showHtmlPreview(vd.content);
          document.getElementById('preview-version-info').textContent = this.dataset.project + '/' + this.dataset.file + ' v' + this.dataset.version;
        }
      });
    });
  } catch (_) {}
}

// ── Show / Hide HTML Preview ──

let currentPreviewHtml = '';
let currentArtifactId = null;

function showHtmlPreview(html) {
  currentPreviewHtml = html;
  currentArtifactId = null;
  document.getElementById('right-panel').classList.add('open');
  document.getElementById('preview-panel').classList.remove('hidden');
  document.getElementById('artifacts-panel').classList.add('hidden');
  document.querySelector('.right-tab[data-panel="preview"]').click();
  document.getElementById('preview-iframe').srcdoc = html;
}

function hideHtmlPreview() {
  document.getElementById('right-panel').classList.remove('open');
  document.getElementById('save-form').style.display = 'none';
  document.getElementById('preview-version-info').textContent = '';
  currentPreviewHtml = '';
  currentArtifactId = null;
}

document.getElementById('preview-close').addEventListener('click', hideHtmlPreview);
document.getElementById('preview-reload').addEventListener('click', function() {
  const iframe = document.getElementById('preview-iframe');
  iframe.srcdoc = iframe.srcdoc;
});
document.getElementById('preview-open-tab').addEventListener('click', function() {
  const iframe = document.getElementById('preview-iframe');
  const blob = new Blob([iframe.srcdoc], { type: 'text/html' });
  window.open(URL.createObjectURL(blob), '_blank');
});

// ── Right Panel Tab Switching ──

document.querySelectorAll('.right-tab').forEach(tab => {
  tab.addEventListener('click', function() {
    document.querySelectorAll('.right-tab').forEach(t => {
      t.style.borderBottomColor = 'transparent';
      t.style.color = 'var(--text-dim)';
      t.style.fontWeight = '400';
    });
    this.style.borderBottomColor = 'var(--accent)';
    this.style.color = 'var(--text)';
    this.style.fontWeight = '500';

    const panel = this.dataset.panel;
    document.getElementById('preview-panel').classList.toggle('hidden', panel !== 'preview');
    document.getElementById('artifacts-panel').classList.toggle('hidden', panel !== 'artifacts');
    if (panel === 'artifacts') loadArtifacts();
  });
});

// ── Artifacts ──

async function loadArtifacts() {
  const list = document.getElementById('artifacts-list');
  try {
    const res = await fetch('/api/artifacts');
    const items = await res.json();
    if (!items.length) {
      list.innerHTML = '<div style="text-align:center;padding:30px;color:var(--text-muted);font-size:12px">No artifacts yet.<br>Generate HTML content to auto-save here.</div>';
      return;
    }
    list.innerHTML = items.map(a => {
      const vcount = a.versions.length;
      const date = new Date(a.updated_at).toLocaleString(undefined, {month:'short', day:'numeric', hour:'2-digit', minute:'2-digit'});
      const summary = a.versions.length > 0 && a.versions[a.versions.length-1].summary;
      return `<div class="artifact-item" data-id="${a.id}" style="background:var(--surface);border:1px solid var(--border);border-radius:var(--radius);padding:8px 10px;margin-bottom:6px;cursor:pointer;transition:all 0.12s">
        <div style="display:flex;align-items:center;gap:6px">
          <span style="font-size:13px">📄</span>
          <div style="flex:1;min-width:0">
            <div class="artifact-name" style="font-size:12px;font-weight:500;color:var(--text);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(a.name)}</div>
            <div style="display:flex;gap:8px;margin-top:2px">
              <span style="font-size:10px;color:var(--text-muted)">${date}</span>
              ${vcount > 1 ? `<span style="font-size:10px;color:var(--accent)">v${vcount}</span>` : ''}
            </div>
          </div>
          <span class="artifact-actions" style="display:flex;gap:2px;flex-shrink:0;align-items:center">
            <button class="artifact-load-btn" data-id="${a.id}" title="Preview" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:2px 8px;border-radius:var(--radius-sm);cursor:pointer;font-size:10px">Preview</button>
            <button class="artifact-rename-btn" data-id="${a.id}" title="Rename" style="background:none;border:none;color:var(--text-muted);padding:2px 4px;cursor:pointer;font-size:11px">✎</button>
            <button class="artifact-del-btn" data-id="${a.id}" title="Delete" style="background:none;border:none;color:var(--red);padding:2px 4px;cursor:pointer;font-size:11px">✕</button>
          </span>
        </div>
        ${summary ? `<div style="font-size:10px;color:var(--text-muted);margin-top:4px;padding-top:4px;border-top:1px solid var(--border)">${esc(summary)}</div>` : ''}
      </div>`;
    }).join('');
  } catch (e) {
    list.innerHTML = '<div style="text-align:center;padding:20px;color:var(--red);font-size:12px">Failed to load artifacts</div>';
  }
}

document.getElementById('artifacts-refresh').addEventListener('click', loadArtifacts);
document.getElementById('artifacts-close').addEventListener('click', hideHtmlPreview);

document.getElementById('artifacts-list').addEventListener('click', async function(e) {
  const loadBtn = e.target.closest('.artifact-load-btn');
  if (loadBtn) {
    const id = loadBtn.dataset.id;
    try {
      const res = await fetch('/api/artifacts/' + encodeURIComponent(id) + '/content');
      const data = await res.json();
      if (data.ok) {
        currentArtifactId = id;
        document.getElementById('preview-panel').classList.remove('hidden');
        document.getElementById('artifacts-panel').classList.add('hidden');
        document.querySelector('.right-tab[data-panel="preview"]').click();
        document.getElementById('preview-iframe').srcdoc = data.content;
        currentPreviewHtml = data.content;
      }
    } catch (_) {}
    return;
  }
  const renameBtn = e.target.closest('.artifact-rename-btn');
  if (renameBtn) {
    const item = renameBtn.closest('.artifact-item');
    const nameEl = item.querySelector('.artifact-name');
    const current = nameEl.textContent;
    const name = prompt('Rename artifact:', current);
    if (name && name !== current) {
      try {
        const res = await fetch('/api/artifacts/' + encodeURIComponent(renameBtn.dataset.id), {
          method: 'PUT', headers: {'Content-Type': 'application/json'},
          body: JSON.stringify({name}),
        });
        const data = await res.json();
        if (data.ok) loadArtifacts();
      } catch (_) {}
    }
    return;
  }
  const delBtn = e.target.closest('.artifact-del-btn');
  if (delBtn) {
    const id = delBtn.dataset.id;
    if (!confirm('Delete this artifact?')) return;
    try {
      const res = await fetch('/api/artifacts/' + encodeURIComponent(id), { method: 'DELETE' });
      const data = await res.json();
      if (data.ok) loadArtifacts();
    } catch (_) {}
    return;
  }
});

// ── Save Artifact Form ──

document.getElementById('preview-save').addEventListener('click', function() {
  const form = document.getElementById('save-form');
  if (form.style.display === 'block') { form.style.display = 'none'; return; }
  const nameInput = document.getElementById('save-artifact-name');
  if (!nameInput.value) {
    nameInput.value = 'Artifact-' + new Date().toLocaleTimeString('en-US', {hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false}).replace(/:/g,'');
  }
  form.style.display = 'block';
});

document.getElementById('save-cancel-btn').addEventListener('click', function() {
  document.getElementById('save-form').style.display = 'none';
});

document.getElementById('save-do-btn').addEventListener('click', async function() {
  const name = document.getElementById('save-artifact-name').value.trim() || 'Untitled';
  const summary = document.getElementById('save-summary').value.trim();
  const html = document.getElementById('preview-iframe').srcdoc;
  if (!html) return;
  const btn = this;
  btn.textContent = '...';
  btn.disabled = true;
  try {
    let res, data;
    if (currentArtifactId) {
      // Save as new version of existing artifact
      res = await fetch('/api/artifacts/' + encodeURIComponent(currentArtifactId) + '/versions', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({content: html, summary: summary || undefined}),
      });
      data = await res.json();
    } else {
      // Create new artifact
      res = await fetch('/api/artifacts', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({name, content: html, session_id: activeTabSessionId()}),
      });
      data = await res.json();
    }
    if (data.ok) {
      document.getElementById('save-form').style.display = 'none';
      document.getElementById('save-summary').value = '';
      if (data.artifact) {
        currentArtifactId = data.artifact.id;
        const vcount = data.artifact.versions.length;
        document.getElementById('preview-version-info').textContent = data.artifact.name + ' v' + vcount;
      }
    } else {
      alert('Save failed: ' + (data.error || 'unknown'));
    }
  } catch (e) {
    alert('Save failed: ' + e.message);
  }
  btn.textContent = 'Save';
  btn.disabled = false;
});

// ── Auto-save artifacts from generation ──

let autoArtifactCount = 0;

function activeTabSessionId() {
  return tabs[activeTabId]?.sessionId || null;
}

function maybeAutoSaveArtifact(html, sessionId) {
  autoArtifactCount++;
  const name = 'Gen-' + autoArtifactCount;
  fetch('/api/artifacts', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({name, content: html, session_id: sessionId || null}),
  }).then(r => r.json()).then(data => {
    if (data.ok) {
      currentArtifactId = data.artifact.id;
      const vcount = data.artifact.versions.length;
      document.getElementById('preview-version-info').textContent = data.artifact.name + ' v' + vcount;
    }
  }).catch(() => {});
}

// ── Init ──

document.addEventListener('DOMContentLoaded', function() {
  createTab('Chat 1');
  loadProviders();
  loadSessions();
  loadAgents();
  loadActiveAgent();
  setInterval(loadSessions, 5000);
});
