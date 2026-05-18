let busy = false;
let providers = [];
let currentProviderName = '';

const emptyState = document.getElementById('empty-state');
const chatMessages = document.getElementById('chat-messages');
const chatInput = document.getElementById('chat-input');
const chatSend = document.getElementById('chat-send');
const modelSelect = document.getElementById('model-select');
const providerBadge = document.getElementById('provider-badge');
const statTokens = document.getElementById('stat-tokens');
const sessionList = document.getElementById('session-list');

function scrollBottom() {
  chatMessages.scrollTop = chatMessages.scrollHeight;
}

function autoResize(el) {
  el.style.height = 'auto';
  el.style.height = Math.min(el.scrollHeight, 120) + 'px';
}

function appendMsg(role, labelText) {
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
  chatMessages.appendChild(scroll);
  scrollBottom();
  return { scroll, text, body, label };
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
  emptyState.style.display = 'none';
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
      preview.textContent = s.preview || '(empty)';
      item.appendChild(preview);
      item.addEventListener('click', async () => {
        chatMessages.querySelectorAll('.msg-scroll').forEach(el => el.remove());
        hideEmpty();
        chatInput.value = '';
        try {
          const r = await fetch('/api/sessions/' + encodeURIComponent(s.id));
          if (!r.ok) return;
          const msgs = await r.json();
          for (const m of msgs) {
            if (m.role === 'user' || m.role === 'assistant') {
              const { text } = appendMsg(m.role, m.role === 'user' ? 'You' : 'AGIOS');
              text.textContent = m.content;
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
    if (existing) { existing.textContent = display; return; }
    const p = document.createElement('div');
    p.className = 'result-text';
    p.style.marginTop = '12px';
    p.style.lineHeight = '1.6';
    p.textContent = display;
    msgBody.appendChild(p);
  } else {
    msgContent.textContent = display;
  }
}

async function sendMessage(text) {
  if (!text.trim() || busy) return;
  busy = true;
  chatSend.disabled = true;
  chatInput.value = '';
  chatInput.style.height = 'auto';
  hideEmpty();

  const { text: userText } = appendMsg('user', 'You');
  userText.textContent = text;

  const { body: msgBody, label: msgLabel, text: msgContent } = appendMsg('assistant', 'AGIOS');
  msgContent.textContent = '⏳';

  let stepEls = null;
  let finalText = '';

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

  const lastMsg = chatMessages.querySelector('.msg.assistant:last-child');
  if (lastMsg) {
    const textEl = lastMsg.querySelector('.text');
    if (textEl && (!textEl.textContent || textEl.textContent === '⏳' || textEl.textContent === '')) {
      textEl.textContent = finalText || '(done)';
    }
    const bodyEl = lastMsg.querySelector('.body');
    if (bodyEl && !bodyEl.textContent.trim()) {
      bodyEl.innerHTML = '<div class="text">' + (finalText || '(done)') + '</div>';
    }
  }

  busy = false;
  chatSend.disabled = false;
  loadSessions();
}

modelSelect.addEventListener('change', function() {
  switchProvider(this.value);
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
  chatMessages.querySelectorAll('.msg-scroll').forEach(el => el.remove());
  emptyState.style.display = 'flex';
  chatInput.value = '';
  chatInput.focus();
});

document.querySelectorAll('.examples button').forEach(btn => {
  btn.addEventListener('click', function() {
    sendMessage(this.dataset.prompt);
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
});

modalClose.addEventListener('click', () => { modalOverlay.classList.remove('open'); clearWeChatPoll(); });
modalOverlay.addEventListener('click', function(e) { if (e.target === this) { this.classList.remove('open'); clearWeChatPoll(); } });

function clearWeChatPoll() { if (window.wechatPollTimer) { clearInterval(window.wechatPollTimer); window.wechatPollTimer = null; } }

modalTabs.forEach(btn => {
  btn.addEventListener('click', function() {
    modalTabs.forEach(b => b.classList.remove('active'));
    this.classList.add('active');
    document.querySelectorAll('.tab-pane').forEach(p => p.classList.remove('active'));
    document.getElementById('tab-' + this.dataset.tab).classList.add('active');
    if (this.dataset.tab === 'providers') renderProviders();
    if (this.dataset.tab === 'skills') renderSkills();
    if (this.dataset.tab === 'wechat') pollWeChatQr();
  });
});

// ── Provider Management ──

async function renderProviders() {
  try {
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

document.getElementById('add-provider-btn').addEventListener('click', async function() {
  const name = document.getElementById('new-provider-name').value.trim();
  const key = document.getElementById('new-provider-key').value.trim();
  const url = document.getElementById('new-provider-url').value.trim();
  const model = document.getElementById('new-provider-model').value.trim();
  if (!name || !key || !url || !model) return;
  await fetch('/api/providers', {
    method: 'POST', headers: {'Content-Type': 'application/json'},
    body: JSON.stringify({name, api_key: key, base_url: url, model}),
  });
  document.getElementById('new-provider-name').value = '';
  document.getElementById('new-provider-key').value = '';
  document.getElementById('new-provider-url').value = '';
  document.getElementById('new-provider-model').value = '';
  renderProviders();
  loadProviders();
});

async function deleteProvider(name) {
  if (!confirm('Delete provider "' + name + '"?')) return;
  await fetch('/api/providers/' + encodeURIComponent(name), {method: 'DELETE'});
  renderProviders();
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
  document.getElementById('add-model-btn').addEventListener('click', async () => {
    const model = document.getElementById('new-model-name').value.trim();
    if (!model) return;
    await fetch('/api/providers/' + encodeURIComponent(providerName) + '/models', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({model}),
    });
    document.getElementById('new-model-name').value = '';
    showModels(providerName);
    loadProviders();
  });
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
  const curatedNames = ['code-review','web-dev','data-science','python-dev','git-workflow','docker-ops','debug','refactor','document','test-writer','security-audit','shell-master'];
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
        if (wechatPollTimer) { clearInterval(wechatPollTimer); wechatPollTimer = null; }
        return;
      }
      if (data.qrcode) {
        qrLoading.style.display = 'none';
        qrImg.style.display = 'inline';
        qrImg.src = 'https://wechaty.js.org/qrcode/' + encodeURIComponent(data.qrcode);
        statusEl.textContent = '📱 Scan QR code with WeChat';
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

document.addEventListener('DOMContentLoaded', function() {
  loadProviders();
  loadSessions();
});
