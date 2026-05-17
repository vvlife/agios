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
        if (!line.startsWith('data: ')) continue;
        const raw = line.slice(6).trim();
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

document.addEventListener('DOMContentLoaded', function() {
  loadProviders();
  loadSessions();
});
