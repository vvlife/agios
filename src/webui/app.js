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
          } else if (ev.type === 'step_result') {
            const idx = ev.result?.step?.id;
            if (idx && stepEls && stepEls[idx - 1]) {
              stepEls[idx - 1].className = 'plan-step done';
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

modalClose.addEventListener('click', () => modalOverlay.classList.remove('open'));
modalOverlay.addEventListener('click', function(e) { if (e.target === this) this.classList.remove('open'); });

modalTabs.forEach(btn => {
  btn.addEventListener('click', function() {
    modalTabs.forEach(b => b.classList.remove('active'));
    this.classList.add('active');
    document.querySelectorAll('.tab-pane').forEach(p => p.classList.remove('active'));
    document.getElementById('tab-' + this.dataset.tab).classList.add('active');
    if (this.dataset.tab === 'providers') renderProviders();
    if (this.dataset.tab === 'skills') renderSkills();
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

// ── Skill Marketplace ──

async function showMarketplace() {
  const pane = document.getElementById('tab-skills');
  pane.innerHTML = `<div style="margin-bottom:12px"><button id="back-skills" style="background:none;border:1px solid var(--border);color:var(--text-dim);padding:4px 12px;border-radius:4px;cursor:pointer;font-size:12px">← Back to skills</button></div>
    <h3 style="margin-bottom:12px">Skill Marketplace</h3>

    <div style="background:var(--bg);border:1px solid var(--border);border-radius:8px;padding:12px;margin-bottom:16px">
      <div style="font-size:13px;font-weight:600;margin-bottom:8px">⭐ Curated Skills</div>
      <div id="curated-list" style="display:flex;flex-wrap:wrap;gap:6px"></div>
    </div>

    <div class="add-form" style="margin-bottom:12px">
      <input id="search-query" placeholder="Search all skills (curated + GitHub + installed)..." style="flex:3" />
      <button id="search-btn">Search</button>
    </div>
    <div id="marketplace-results"></div>

    <hr style="border-color:var(--border);margin:16px 0">
    <p style="color:var(--text-dim);font-size:12px;margin-bottom:6px">Install by name from curated registry:</p>
    <div class="add-form" style="margin-bottom:12px">
      <input id="install-name" placeholder="e.g. code-review, web-dev, debug..." style="flex:2" />
      <button id="install-name-btn">Install</button>
    </div>

    <p style="color:var(--text-dim);font-size:12px;margin-bottom:6px">Or import from a direct URL:</p>
    <div class="add-form">
      <input id="import-url" placeholder="https://raw.githubusercontent.com/.../skill.json" style="flex:3" />
      <button id="import-btn">Import</button>
    </div>`;

  document.getElementById('back-skills').addEventListener('click', () => {
    renderSkills();
  });

  // Show curated skills
  const curatedList = document.getElementById('curated-list');
  const curatedNames = ['code-review','web-dev','data-science','python-dev','git-workflow','docker-ops','debug','refactor','document','test-writer','security-audit','shell-master'];
  for (const name of curatedNames) {
    const chip = document.createElement('span');
    chip.className = 'model-chip';
    chip.style.cursor = 'pointer';
    chip.textContent = name;
    chip.title = 'Click to install';
    chip.addEventListener('click', async () => {
      chip.textContent = '...';
      await installNamedSkill(name);
      chip.textContent = '✓ ' + name;
      chip.style.borderColor = 'var(--green)';
    });
    curatedList.appendChild(chip);
  }

  document.getElementById('search-btn').addEventListener('click', async () => {
    const query = document.getElementById('search-query').value.trim();
    if (!query) return;
    const resultsDiv = document.getElementById('marketplace-results');
    resultsDiv.innerHTML = '<p style="color:var(--text-dim);font-size:12px">Searching...</p>';
    try {
      const res = await fetch('/api/skills/search', {
        method: 'POST', headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({query}),
      });
      const results = await res.json();
      if (results.length === 0) {
        resultsDiv.innerHTML = '<p style="color:var(--text-dim);font-size:12px">No skills found. Try a different query.</p>';
        return;
      }
      resultsDiv.innerHTML = '';
      for (const r of results) {
        const row = document.createElement('div');
        row.className = 'item-row';
        row.innerHTML = `<span class="name">${esc(r.name)}</span>
          <span class="detail" style="font-size:11px">${esc(r.source)} — ${esc(r.description ? r.description.slice(0, 60) : '')}</span>`;
        if (r.source.includes('installed')) {
          row.innerHTML += `<span class="badge" style="color:var(--green)">✓ installed</span>`;
        } else if (r.url) {
          row.innerHTML += `<button class="install-btn" data-url="${esc(r.url)}">Install</button>`;
        }
        resultsDiv.appendChild(row);
        const btn = row.querySelector('.install-btn');
        if (btn) {
          btn.addEventListener('click', async function() {
            this.textContent = '...';
            this.disabled = true;
            await importSkillUrl(this.dataset.url);
            this.textContent = '✓';
          });
        }
      }
    } catch (_) {
      resultsDiv.innerHTML = '<p style="color:var(--red);font-size:12px">Search failed.</p>';
    }
  });

  document.getElementById('install-name-btn').addEventListener('click', async () => {
    const name = document.getElementById('install-name').value.trim();
    if (!name) return;
    document.getElementById('install-name-btn').textContent = '...';
    await installNamedSkill(name);
    document.getElementById('install-name-btn').textContent = 'Install';
    document.getElementById('install-name').value = '';
  });

  document.getElementById('import-btn').addEventListener('click', async () => {
    const url = document.getElementById('import-url').value.trim();
    if (!url) return;
    await importSkillUrl(url);
    document.getElementById('import-url').value = '';
  });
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

document.getElementById('add-skill-btn').addEventListener('click', async function() {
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
});

async function deleteSkill(name) {
  if (!confirm('Delete skill "' + name + '"?')) return;
  await fetch('/api/skills/' + encodeURIComponent(name), {method: 'DELETE'});
  renderSkills();
}

function esc(s) { return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }

document.addEventListener('DOMContentLoaded', function() {
  loadProviders();
  loadSessions();
});
