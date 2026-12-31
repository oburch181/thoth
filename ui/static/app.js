const state = {
  topics: [],
  questions: [],
  currentQuestionId: null,
  currentQuestion: null,
  paperTitleMap: {},
  chatHistory: [],
  activeJobs: [],
  pollTimer: null,
  showLog: false,
  routeDecision: null,
  routeTimer: null,
  forceNew: false,
  pendingJobStartedAt: null,
  dismissedJobIds: new Set(),
  modelsByProfile: {
    "thoth-local": ["Qwen3.8-27B-UD-Q8_K_XL"],
    "thoth-cloud": ["gemini-2.5-pro", "gemini-2.5-flash"],
  },
};

const els = {
  topicSelect: document.getElementById("topicSelect"),
  deleteTopicBtn: document.getElementById("deleteTopicBtn"),
  questionSelect: document.getElementById("questionSelect"),
  questionStatus: document.getElementById("questionStatus"),
  versionSelect: document.getElementById("versionSelect"),
  questionTitle: document.getElementById("questionTitle"),
  topicSubtitle: document.getElementById("topicSubtitle"),
  liveProgress: document.getElementById("liveProgress"),
  reportContent: document.getElementById("reportContent"),
  sourcesList: document.getElementById("sourcesList"),
  sourceCount: document.getElementById("sourceCount"),
  changesList: document.getElementById("changesList"),
  changeCount: document.getElementById("changeCount"),
  systemContent: document.getElementById("systemContent"),
  activeProfile: document.getElementById("activeProfile"),
  activeModel: document.getElementById("activeModel"),
  bridgeDot: document.getElementById("bridgeDot"),
  newResearchBtn: document.getElementById("newResearchBtn"),
  researchModal: document.getElementById("researchModal"),
  researchModalBackdrop: document.getElementById("researchModalBackdrop"),
  researchModalClose: document.getElementById("researchModalClose"),
  researchForm: document.getElementById("researchForm"),
  resPrompt: document.getElementById("resPrompt"),
  routePreview: document.getElementById("routePreview"),
  resTargetPapers: document.getElementById("resTargetPapers"),
  resModelSummary: document.getElementById("resModelSummary"),
  resSubmitBtn: document.getElementById("resSubmitBtn"),
  researchError: document.getElementById("researchError"),
  chatMessages: document.getElementById("chatMessages"),
  chatForm: document.getElementById("chatForm"),
  chatInput: document.getElementById("chatInput"),
  chatSend: document.getElementById("chatSend"),
  sourceModal: document.getElementById("sourceModal"),
  modalBackdrop: document.getElementById("modalBackdrop"),
  modalClose: document.getElementById("modalClose"),
  modalTitle: document.getElementById("modalTitle"),
  modalMeta: document.getElementById("modalMeta"),
  modalBody: document.getElementById("modalBody"),
  modalPdfLink: document.getElementById("modalPdfLink"),
};

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderInlineMarkdown(text) {
  let out = escapeHtml(text);
  out = out.replace(/`([^`]+)`/g, "<code>$1</code>");
  out = out.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  out = out.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  out = out.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
    '<a href="$2" target="_blank" rel="noopener">$1</a>'
  );
  out = out.replace(/\[paper:([0-9a-fA-F-]{36})\]/g, (_, pid) => {
    const fullTitle = state.paperTitleMap[pid] || pid;
    const shortTitle = state.paperTitleMap[pid]
      ? state.paperTitleMap[pid].slice(0, 28) + (state.paperTitleMap[pid].length > 28 ? "..." : "")
      : pid.slice(0, 8);
    return `<button type="button" class="cite-btn" data-paper-id="${pid}" title="${escapeHtml(fullTitle)}">${escapeHtml(shortTitle)}</button>`;
  });
  return out;
}

function renderTable(lines) {
  const parseRow = (line) =>
    line
      .trim()
      .replace(/^\|/, "")
      .replace(/\|$/, "")
      .split("|")
      .map((cell) => cell.trim());

  const headers = parseRow(lines[0]);
  const rows = lines.slice(2).map(parseRow);
  const thead = `<thead><tr>${headers.map((h) => `<th>${renderInlineMarkdown(h)}</th>`).join("")}</tr></thead>`;
  const tbody = `<tbody>${rows
    .map((r) => `<tr>${r.map((c) => `<td>${renderInlineMarkdown(c)}</td>`).join("")}</tr>`)
    .join("")}</tbody>`;
  return `<div class="table-wrap"><table>${thead}${tbody}</table></div>`;
}

function renderMarkdown(md) {
  if (!md) return "";
  const lines = md.replace(/\r\n/g, "\n").split("\n");
  const out = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Fenced code blocks
    if (line.trim().startsWith("```")) {
      const codeLines = [];
      i += 1;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i]);
        i += 1;
      }
      i += 1;
      out.push(`<pre><code>${escapeHtml(codeLines.join("\n"))}</code></pre>`);
      continue;
    }

    // Horizontal rule
    if (/^\s*(?:---|\*\*\*|___)\s*$/.test(line)) {
      out.push("<hr />");
      i += 1;
      continue;
    }

    // Headings h1-h4
    const hMatch = line.match(/^(#{1,4})\s+(.+)$/);
    if (hMatch) {
      const level = hMatch[1].length;
      out.push(`<h${level}>${renderInlineMarkdown(hMatch[2])}</h${level}>`);
      i += 1;
      continue;
    }

    // Markdown table
    if (
      line.includes("|") &&
      i + 1 < lines.length &&
      /^\s*\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1])
    ) {
      const tableLines = [line, lines[i + 1]];
      i += 2;
      while (i < lines.length && lines[i].includes("|") && lines[i].trim() !== "") {
        tableLines.push(lines[i]);
        i += 1;
      }
      out.push(renderTable(tableLines));
      continue;
    }

    // Blockquote
    if (line.trim().startsWith("> ")) {
      const quoteLines = [];
      while (i < lines.length && lines[i].trim().startsWith("> ")) {
        quoteLines.push(lines[i].trim().slice(2));
        i += 1;
      }
      out.push(`<blockquote>${quoteLines.map(renderInlineMarkdown).join("<br />")}</blockquote>`);
      continue;
    }

    // Unordered list
    if (/^\s*[-*]\s+/.test(line)) {
      const items = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        items.push(`<li>${renderInlineMarkdown(lines[i].replace(/^\s*[-*]\s+/, ""))}</li>`);
        i += 1;
      }
      out.push(`<ul>${items.join("")}</ul>`);
      continue;
    }

    // Ordered list
    if (/^\s*\d+\.\s+/.test(line)) {
      const items = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(`<li>${renderInlineMarkdown(lines[i].replace(/^\s*\d+\.\s+/, ""))}</li>`);
        i += 1;
      }
      out.push(`<ol>${items.join("")}</ol>`);
      continue;
    }

    // Blank line
    if (line.trim() === "") {
      i += 1;
      continue;
    }

    // Paragraph (collect consecutive plain lines)
    const paraLines = [];
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !lines[i].trim().startsWith("```") &&
      !/^#{1,4}\s+/.test(lines[i]) &&
      !/^\s*(?:---|\*\*\*|___)\s*$/.test(lines[i]) &&
      !lines[i].trim().startsWith("> ") &&
      !/^\s*[-*]\s+/.test(lines[i]) &&
      !/^\s*\d+\.\s+/.test(lines[i])
    ) {
      paraLines.push(lines[i]);
      i += 1;
    }
    out.push(`<p>${paraLines.map(renderInlineMarkdown).join("<br />")}</p>`);
  }

  return out.join("\n");
}

async function fetchJson(url, opts) {
  const res = await fetch(url, opts);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(data.detail || `HTTP ${res.status}`);
  }
  return data;
}

async function loadHealth() {
  try {
    const data = await fetchJson("/api/health");
    const llm = data.llm || {};
    els.bridgeDot.className = `bridge-dot ${data.bridge_connected ? "ok" : "off"}`;
    els.bridgeDot.title = data.bridge_connected
      ? "Hermes bridge: ready"
      : "Hermes bridge: offline (start with ./scripts/start.sh)";

    const savedProfile = localStorage.getItem("thoth.activeProfile");
    const savedModel = localStorage.getItem("thoth.activeModel");

    if (savedProfile === "thoth-local" || savedProfile === "thoth-cloud") {
      els.activeProfile.value = savedProfile;
    } else if (llm.provider === "cloud" || llm.provider === "gemini") {
      els.activeProfile.value = "thoth-cloud";
    } else {
      els.activeProfile.value = "thoth-local";
    }
    await loadResearchModels(savedModel || llm.model);
  } catch (err) {
    els.bridgeDot.className = "bridge-dot off";
  }
}

async function loadTopics() {
  state.topics = await fetchJson("/api/topics");
  els.topicSelect.innerHTML = "";
  if (!state.topics.length) {
    els.topicSelect.innerHTML = '<option value="">No topics yet</option>';
    els.deleteTopicBtn.classList.add("hidden");
    await loadQuestions("");
    return;
  }
  els.deleteTopicBtn.classList.remove("hidden");
  for (const t of state.topics) {
    const opt = document.createElement("option");
    opt.value = t.id;
    opt.dataset.slug = t.slug;
    opt.textContent = `${t.name} (${t.question_count})`;
    els.topicSelect.appendChild(opt);
  }
  await loadQuestions(state.topics[0].id);
}

async function loadQuestions(topicId) {
  const url = topicId ? `/api/questions?topic_id=${encodeURIComponent(topicId)}` : "/api/questions";
  state.questions = await fetchJson(url);
  els.questionSelect.innerHTML = "";
  if (!state.questions.length) {
    els.questionSelect.innerHTML = '<option value="">No prompts</option>';
    state.currentQuestionId = null;
    state.currentQuestion = null;
    els.questionTitle.textContent = "No research prompts in this topic";
    els.topicSubtitle.textContent = "";
    els.questionStatus.textContent = "none";
    els.questionStatus.className = "badge muted";
    els.reportContent.innerHTML = "Run deep research via Hermes to populate this topic.";
    els.sourcesList.innerHTML = "No papers linked yet.";
    els.sourceCount.textContent = "0";
    return;
  }
  for (const q of state.questions) {
    const opt = document.createElement("option");
    opt.value = q.id;
    const text = q.is_overview ? "Overview" : q.question;
    opt.textContent = text.length > 76 ? `${text.slice(0, 76)}...` : text;
    els.questionSelect.appendChild(opt);
  }
  await loadQuestionDetail(state.questions[0].id);
}

async function loadQuestionDetail(questionId, version = null) {
  state.currentQuestionId = questionId;
  state.chatHistory = [];
  const vParam = version ? `?version=${encodeURIComponent(version)}` : "";
  const data = await fetchJson(`/api/questions/${encodeURIComponent(questionId)}${vParam}`);
  const q = data.question;
  state.currentQuestion = q;
  const papers = data.papers || [];
  const versions = data.versions || [];
  const changes = data.changes || [];

  if (versions.length > 1) {
    els.versionSelect.innerHTML = versions
      .map((v) => `<option value="${v}">v${v}${v === versions[0] ? " (latest)" : ""}</option>`)
      .join("");
    els.versionSelect.value = String(data.report?.version || versions[0]);
    els.versionSelect.classList.remove("hidden");
  } else {
    els.versionSelect.classList.add("hidden");
  }

  state.paperTitleMap = {};
  for (const p of papers) {
    state.paperTitleMap[p.id] = p.title;
  }

  els.questionTitle.textContent = q.question;
  els.topicSubtitle.textContent = `${q.topic_name} (${q.topic_slug})`;
  els.questionStatus.textContent = q.status;
  els.questionStatus.className = `badge ${q.status}`;

  await renderLiveProgress(q, papers);

  if (data.report && data.report.content_md) {
    els.reportContent.classList.remove("empty-state");
    els.reportContent.innerHTML = renderMarkdown(data.report.content_md);
  } else {
    els.reportContent.classList.add("empty-state");
    els.reportContent.innerHTML =
      "No synthesis report saved yet for this question. Check the Primary Sources tab or run Hermes to complete synthesis.";
  }

  els.sourceCount.textContent = String(papers.length);
  if (!papers.length) {
    els.sourcesList.classList.add("empty-state");
    els.sourcesList.innerHTML = "No papers linked to this question yet.";
  } else {
    els.sourcesList.classList.remove("empty-state");
    els.sourcesList.innerHTML = papers
      .map(
        (p) => `
      <div class="source-card">
        <div>
          <h3>${escapeHtml(p.title)}</h3>
          <div class="muted small">
            ${p.published_year || "n.d."} &middot; status: <strong>${escapeHtml(p.link_status)}</strong>
            ${p.doi ? ` &middot; DOI: ${escapeHtml(p.doi)}` : ""}
            ${p.arxiv_id ? ` &middot; arXiv: ${escapeHtml(p.arxiv_id)}` : ""}
          </div>
          ${p.relevance_note ? `<div class="muted small">${escapeHtml(p.relevance_note)}</div>` : ""}
        </div>
        <button type="button" class="btn secondary" data-paper-id="${p.id}">View Source</button>
      </div>`
      )
      .join("");
  }

  els.changeCount.textContent = String(changes.length);
  if (!changes.length) {
    els.changesList.classList.add("empty-state");
    els.changesList.innerHTML = "No refresh or update changes logged for this topic yet.";
  } else {
    els.changesList.classList.remove("empty-state");
    els.changesList.innerHTML = changes
      .map(
        (c) => `
      <div class="source-card">
        <div>
          <h3>${escapeHtml(c.summary)}</h3>
          <div class="muted small">
            <span class="status-chip">${escapeHtml(c.change_type)}</span>
            &middot; ${escapeHtml(new Date(c.created_at).toLocaleString())}
          </div>
        </div>
      </div>`
      )
      .join("");
  }
}

function renderStructuredValue(val) {
  if (val === null || val === undefined) return '<span class="muted">None</span>';
  if (Array.isArray(val)) {
    if (!val.length) return '<span class="muted">None</span>';
    return `<ul class="note-list">${val
      .map((item) => `<li>${typeof item === "object" ? renderStructuredValue(item) : escapeHtml(String(item))}</li>`)
      .join("")}</ul>`;
  }
  if (typeof val === "object") {
    return Object.entries(val)
      .map(
        ([k, v]) => `
      <div class="note-group">
        <div class="note-key">${escapeHtml(k.replace(/_/g, " "))}</div>
        <div>${renderStructuredValue(v)}</div>
      </div>`
      )
      .join("");
  }
  return `<span>${escapeHtml(String(val))}</span>`;
}

function renderCitationsList(citations) {
  if (!Array.isArray(citations) || !citations.length) {
    return '<p class="muted">No extracted citations.</p>';
  }
  return `<div class="citation-cards">${citations
    .map((c) => {
      if (typeof c === "string") {
        return `<div class="citation-card">${escapeHtml(c)}</div>`;
      }
      const claim = c.claim || c.quote || c.finding || JSON.stringify(c);
      const loc = c.location || c.section || "";
      return `
        <div class="citation-card">
          <div>${escapeHtml(claim)}</div>
          ${loc ? `<span class="citation-loc">${escapeHtml(loc)}</span>` : ""}
        </div>`;
    })
    .join("")}</div>`;
}

async function openPaperModal(paperId) {
  els.modalTitle.textContent = "Loading primary source...";
  els.modalMeta.textContent = "";
  els.modalBody.innerHTML = "";
  els.modalPdfLink.classList.add("hidden");
  els.sourceModal.classList.remove("hidden");

  try {
    const qParam = state.currentQuestionId ? `?question_id=${encodeURIComponent(state.currentQuestionId)}` : "";
    const data = await fetchJson(`/api/papers/${encodeURIComponent(paperId)}${qParam}`);
    const p = data.paper;
    const a = data.analysis;

    els.modalTitle.textContent = p.title;
    const authors = Array.isArray(p.authors) ? p.authors.join(", ") : "";
    els.modalMeta.textContent = [p.published_year, authors, p.doi ? `DOI: ${p.doi}` : "", p.arxiv_id ? `arXiv: ${p.arxiv_id}` : ""]
      .filter(Boolean)
      .join(" | ");

    if (data.has_pdf) {
      els.modalPdfLink.href = `/api/papers/${encodeURIComponent(paperId)}/pdf`;
      els.modalPdfLink.classList.remove("hidden");
    }

    const parts = [];
    if (a) {
      parts.push(`
        <div class="source-section">
          <h4>Structured Summary</h4>
          <div class="source-summary-box">${escapeHtml(a.summary)}</div>
        </div>
        <div class="source-section">
          <h4>Notes</h4>
          <div class="notes-grid">${renderStructuredValue(a.notes)}</div>
        </div>
        <div class="source-section">
          <h4>Extracted Citations</h4>
          ${renderCitationsList(a.citations)}
        </div>
      `);
    }
    if (p.abstract_text) {
      parts.push(`
        <div class="source-section">
          <h4>Abstract</h4>
          <p>${escapeHtml(p.abstract_text)}</p>
        </div>
      `);
    }
    if (data.md_content) {
      parts.push(`
        <div class="source-section">
          <h4>Converted Primary Source</h4>
          <div class="source-md-box markdown-body">${renderMarkdown(data.md_content)}</div>
        </div>
      `);
    }
    els.modalBody.innerHTML = parts.join("") || '<p class="muted">No extracted content stored for this paper yet.</p>';
  } catch (err) {
    els.modalTitle.textContent = "Error loading paper";
    els.modalBody.innerHTML = `<p class="muted">${escapeHtml(err.message)}</p>`;
  }
}

function appendChatMessage(role, content, isHtml = false) {
  const div = document.createElement("div");
  div.className = `msg ${role}`;
  if (isHtml) {
    div.innerHTML = content;
  } else {
    div.textContent = content;
  }
  els.chatMessages.appendChild(div);
  els.chatMessages.scrollTop = els.chatMessages.scrollHeight;
}

document.addEventListener("click", (e) => {
  const btn = e.target.closest("[data-paper-id]");
  if (btn) {
    openPaperModal(btn.getAttribute("data-paper-id"));
    return;
  }
  const tab = e.target.closest(".tab");
  if (tab) {
    document.querySelectorAll(".tab").forEach((t) => t.classList.remove("active"));
    document.querySelectorAll(".tab-body").forEach((b) => b.classList.remove("active"));
    tab.classList.add("active");
    document.getElementById(`${tab.dataset.tab}Tab`).classList.add("active");
    if (tab.dataset.tab === "system") {
      loadSystemInfo();
    }
  }
});

els.topicSelect.addEventListener("change", () => loadQuestions(els.topicSelect.value));
els.deleteTopicBtn.addEventListener("click", async () => {
  const opt = els.topicSelect.selectedOptions[0];
  const slug = opt?.dataset.slug;
  if (!slug) return;
  if (!window.confirm(`Delete topic "${opt.textContent}" and all its questions, analyses, and reports?`)) {
    return;
  }
  await fetchJson(`/api/topics/${encodeURIComponent(slug)}`, { method: "DELETE" });
  await loadTopics();
});
els.questionSelect.addEventListener("change", () => {
  if (els.questionSelect.value) loadQuestionDetail(els.questionSelect.value);
});
els.versionSelect.addEventListener("change", () => {
  if (state.currentQuestionId && els.versionSelect.value) {
    loadQuestionDetail(state.currentQuestionId, els.versionSelect.value);
  }
});
els.modalClose.addEventListener("click", () => els.sourceModal.classList.add("hidden"));
els.modalBackdrop.addEventListener("click", () => els.sourceModal.classList.add("hidden"));

els.chatForm.addEventListener("submit", async (e) => {
  e.preventDefault();
  const text = els.chatInput.value.trim();
  if (!text) return;

  els.chatInput.value = "";
  els.chatSend.disabled = true;
  appendChatMessage("user", text);
  state.chatHistory.push({ role: "user", content: text });

  const pendingMsg = document.createElement("div");
  pendingMsg.className = "msg assistant";
  pendingMsg.innerHTML = `<span class="progress-title"><span class="spinner" aria-hidden="true"></span><span>Thinking...</span></span>`;
  els.chatMessages.appendChild(pendingMsg);
  els.chatMessages.scrollTop = els.chatMessages.scrollHeight;

  try {
    const res = await fetchJson("/api/chat", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        question_id: state.currentQuestionId,
        scope: "auto",
        provider: els.activeProfile.value === "thoth-cloud" ? "cloud" : "local",
        model: els.activeModel.value || null,
        messages: state.chatHistory,
      }),
    });
    pendingMsg.remove();
    state.chatHistory.push({ role: "assistant", content: res.reply });
    appendChatMessage("assistant", renderMarkdown(res.reply), true);
  } catch (err) {
    pendingMsg.remove();
    appendChatMessage("assistant", `Error: ${err.message}`);
  } finally {
    els.chatSend.disabled = false;
  }
});

async function loadSystemInfo() {
  try {
    const data = await fetchJson("/api/system");
    const tablesHtml = (data.tables || [])
      .map(
        (t) => `
      <div class="schema-card">
        <div class="schema-card-header">
          <span>${escapeHtml(t.name)}</span>
          <span class="muted small">${t.row_count} rows</span>
        </div>
        <table>
          <thead><tr><th>Column</th><th>Type</th><th>Nullable</th></tr></thead>
          <tbody>
            ${t.columns
              .map(
                (c) => `
              <tr>
                <td><code>${escapeHtml(c.name)}</code></td>
                <td class="muted">${escapeHtml(c.type)}</td>
                <td class="muted">${c.nullable ? "yes" : "no"}</td>
              </tr>`
              )
              .join("")}
          </tbody>
        </table>
      </div>`
      )
      .join("");

    const playbooksHtml = (data.playbooks || [])
      .map(
        (p) => `
      <div class="playbook-card">
        <div class="playbook-header">
          <h3>${escapeHtml(p.title)}</h3>
          <code class="muted small">${escapeHtml(p.path)}</code>
        </div>
        <div class="markdown-body">${renderMarkdown(p.content_md)}</div>
      </div>`
      )
      .join("");

    els.systemContent.classList.remove("empty-state");
    els.systemContent.innerHTML = `
      <div class="system-section">
        <h2>Hermes Playbooks &amp; Contract</h2>
        ${playbooksHtml}
      </div>
      <div class="system-section">
        <h2>PostgreSQL Schema</h2>
        <div class="schema-grid">${tablesHtml}</div>
      </div>
    `;
  } catch (err) {
    els.systemContent.innerHTML = `<p class="muted">Error loading system info: ${escapeHtml(err.message)}</p>`;
  }
}

loadHealth();
loadTopics();

async function renderLiveProgress(question, papers) {
  let jobs = [];
  try {
    jobs = await fetchJson("/api/research/jobs");
  } catch (_) {
    jobs = [];
  }
  state.activeJobs = jobs;
  const runningJobs = jobs.filter((j) => j.status === "running");
  const isJobForQuestion = (j) =>
    (j.question_id && j.question_id === question.id) ||
    j.topic_slug === question.topic_slug ||
    j.question.toLowerCase() === question.question.toLowerCase();

  const activeRunningJob = runningJobs.find(isJobForQuestion) || runningJobs[0] || null;
  const recentTerminalJob = jobs.find(
    (j) =>
      (j.status === "failed" || j.status === "stopped") &&
      !state.dismissedJobIds.has(j.job_id) &&
      isJobForQuestion(j)
  );
  const matchingJob = activeRunningJob || recentTerminalJob || jobs.find(isJobForQuestion) || null;
  const isRunningThisQuestion = Boolean(activeRunningJob && isJobForQuestion(activeRunningJob));

  const isActiveQuestion = question && question.status !== "synthesized" && !recentTerminalJob;
  if (!activeRunningJob && !recentTerminalJob && (!question || question.status === "synthesized")) {
    els.liveProgress.classList.add("hidden");
    els.liveProgress.classList.remove("failed");
    stopPolling();
    return;
  }

  const counts = { discovered: 0, selected: 0, converted: 0, analyzed: 0 };
  for (const p of papers) {
    if (counts[p.link_status] !== undefined) counts[p.link_status] += 1;
  }
  const pendingCount = counts.discovered + counts.selected + counts.converted;
  const targetGoal = activeRunningJob
    ? (activeRunningJob.target_papers || question.target_paper_count || 5)
    : (question.target_paper_count || 5);
  const analyzedDisplay =
    counts.analyzed >= targetGoal
      ? `<strong>${counts.analyzed}</strong>`
      : `<strong>${counts.analyzed}/${targetGoal}</strong>`;

  let currentStep = 1;
  if (activeRunningJob) {
    if (!isRunningThisQuestion) {
      // Running a brand-new topic/question not yet selected in the dropdown
      currentStep = 1;
    } else {
      const sinceMs = new Date(activeRunningJob.started_at).getTime() - 5000;
      const runPapers = papers.filter(
        (p) => p.updated_at && new Date(p.updated_at).getTime() >= sinceMs
      );
      const runCounts = { discovered: 0, selected: 0, converted: 0, analyzed: 0 };
      for (const p of runPapers) {
        if (runCounts[p.link_status] !== undefined) runCounts[p.link_status] += 1;
      }
      const target = activeRunningJob.target_papers || question.target_paper_count || 5;
      if (runCounts.analyzed >= target && runCounts.selected === 0 && runCounts.converted === 0) {
        currentStep = 5;
      } else if (runCounts.converted > 0 || runCounts.analyzed > 0) {
        currentStep = 4;
      } else if (runCounts.selected > 0) {
        currentStep = 3;
      } else if (runPapers.length > 0 || activeRunningJob.question_id) {
        currentStep = 2;
      } else {
        currentStep = 1;
      }
    }
  } else if (question.status === "synthesized") {
    currentStep = 5;
  } else if (counts.analyzed > 0 && counts.selected === 0 && counts.converted === 0) {
    currentStep = 5;
  } else if (counts.converted > 0 || counts.analyzed > 0) {
    currentStep = 4;
  } else if (counts.selected > 0) {
    currentStep = 3;
  } else if (papers.length > 0) {
    currentStep = 2;
  }

  const steps = [
    { num: 1, label: "1. Register" },
    { num: 2, label: "2. Discover" },
    { num: 3, label: "3. Select" },
    { num: 4, label: "4. Fetch & Analyze" },
    { num: 5, label: "5. Synthesize" },
  ];
  const stepperHtml = `<div class="playbook-stepper">${steps
    .map((s) => {
      const cls = s.num < currentStep ? "done" : s.num === currentStep ? "active" : "";
      return `<span class="step-pill ${cls}">${s.label}</span>`;
    })
    .join("")}</div>`;

  const recentPapers = [...papers]
    .filter((p) => p.updated_at)
    .sort((a, b) => new Date(b.updated_at) - new Date(a.updated_at))
    .slice(0, 4);

  const recentHtml = recentPapers.length
    ? `<div class="recent-activity">
        ${recentPapers
          .map(
            (p) => `
          <div class="recent-item">
            <span class="status-chip">${escapeHtml(p.link_status)}</span>
            <button type="button" class="cite-btn" data-paper-id="${p.id}">${escapeHtml(p.title.slice(0, 72))}${p.title.length > 72 ? "..." : ""}</button>
          </div>`
          )
          .join("")}
      </div>`
    : "";

  let logHtml = "";
  if (matchingJob && state.showLog) {
    try {
      const detail = await fetchJson(`/api/research/jobs/${encodeURIComponent(matchingJob.job_id)}`);
      logHtml = `<pre class="log-drawer">${escapeHtml(detail.log_tail || "Hermes is working... live agent log will stream here.")}</pre>`;
    } catch (_) {
      logHtml = "";
    }
  }

  const isTerminalFailure = Boolean(!activeRunningJob && recentTerminalJob);
  els.liveProgress.classList.toggle("failed", isTerminalFailure);

  let activeBanner = `<span class="progress-title"><span class="spinner" aria-hidden="true"></span><span><strong>In progress</strong> (${escapeHtml(question.status)})</span></span>`;
  if (activeRunningJob) {
    activeBanner = `<span class="progress-title"><span class="spinner" aria-hidden="true"></span><span><strong>Deep research running</strong> (${escapeHtml(activeRunningJob.profile)}: ${escapeHtml(activeRunningJob.topic_name)})</span></span>`;
  } else if (recentTerminalJob) {
    const reason =
      recentTerminalJob.status === "stopped"
        ? "Deep research stopped"
        : `Deep research failed (exit ${recentTerminalJob.returncode ?? "?"})`;
    activeBanner = `<strong>${escapeHtml(reason)}</strong> (${escapeHtml(recentTerminalJob.topic_name)})`;
  }

  els.liveProgress.classList.remove("hidden");
  els.liveProgress.innerHTML = `
    <div class="progress-row">
      <div>${activeBanner}</div>
      <div class="progress-steps">
        <span>Total: <strong>${papers.length}</strong></span>
        <span>Queued: <strong>${pendingCount}</strong></span>
        <span>Analyzed: ${analyzedDisplay}</span>
        ${
          activeRunningJob
            ? `<button type="button" class="btn danger" id="stopJobBtn">Stop</button>`
            : ""
        }
        ${
          recentTerminalJob
            ? `<button type="button" class="btn secondary" id="dismissJobBtn">Dismiss</button>`
            : ""
        }
        ${
          matchingJob
            ? `<button type="button" class="btn secondary" id="toggleLogBtn">${state.showLog ? "Hide Log" : "Show Log"}</button>`
            : ""
        }
      </div>
    </div>
    ${stepperHtml}
    ${recentHtml}
    ${logHtml}
  `;

  const logEl = els.liveProgress.querySelector(".log-drawer");
  if (logEl) {
    logEl.scrollTop = logEl.scrollHeight;
  }

  const stopBtn = document.getElementById("stopJobBtn");
  if (stopBtn && activeRunningJob) {
    stopBtn.addEventListener("click", async () => {
      stopBtn.disabled = true;
      await fetchJson(`/api/research/jobs/${encodeURIComponent(activeRunningJob.job_id)}/stop`, {
        method: "POST",
      });
      await renderLiveProgress(question, papers);
    });
  }

  const dismissBtn = document.getElementById("dismissJobBtn");
  if (dismissBtn && recentTerminalJob) {
    dismissBtn.addEventListener("click", () => {
      state.dismissedJobIds.add(recentTerminalJob.job_id);
      renderLiveProgress(question, papers);
    });
  }

  const toggleBtn = document.getElementById("toggleLogBtn");
  if (toggleBtn) {
    toggleBtn.addEventListener("click", () => {
      state.showLog = !state.showLog;
      renderLiveProgress(question, papers);
    });
  }

  if (activeRunningJob || isActiveQuestion) {
    startPolling();
  } else {
    stopPolling();
  }
}

function startPolling() {
  if (state.pollTimer) return;
  state.pollTimer = setInterval(async () => {
    try {
      const jobs = await fetchJson("/api/research/jobs");
      const hasRunning = jobs.some((j) => j.status === "running");

      if (state.pendingJobStartedAt) {
        const allQuestions = await fetchJson("/api/questions");
        const cutoff = state.pendingJobStartedAt - 10000;
        const created = allQuestions.find(
          (q) => new Date(q.created_at).getTime() >= cutoff
        );
        if (created) {
          state.pendingJobStartedAt = null;
          state.topics = await fetchJson("/api/topics");
          els.topicSelect.innerHTML = "";
          for (const t of state.topics) {
            const opt = document.createElement("option");
            opt.value = t.id;
            opt.textContent = `${t.name} (${t.question_count})`;
            els.topicSelect.appendChild(opt);
          }
          els.topicSelect.value = created.topic_id;
          await loadQuestions(created.topic_id);
          els.questionSelect.value = created.id;
          await loadQuestionDetail(created.id);
          return;
        }
      }

      if (state.currentQuestionId) {
        await loadQuestionDetail(state.currentQuestionId);
      } else if (hasRunning) {
        await loadTopics();
      } else {
        stopPolling();
      }
    } catch (_) {}
  }, 4000);
}

function stopPolling() {
  if (state.pollTimer) {
    clearInterval(state.pollTimer);
    state.pollTimer = null;
  }
}

function renderRoutePreview() {
  const d = state.routeDecision;
  if (!d) {
    els.routePreview.classList.add("hidden");
    return;
  }

  let label = "";
  let toggleHtml = "";
  if (d.action === "refresh_topic" && !state.forceNew) {
    label = `<strong>Refresh topic:</strong> ${escapeHtml(d.topic_name)} (find papers &amp; update existing prompts)`;
    toggleHtml = `<button type="button" class="btn secondary" id="routeOverrideBtn">New prompt instead</button>`;
  } else if (d.action === "extend" && !state.forceNew) {
    label = `<strong>Extending existing:</strong> ${escapeHtml(d.topic_name)} (${d.paper_count} papers)`;
    toggleHtml = `<button type="button" class="btn secondary" id="routeOverrideBtn">Start new instead</button>`;
  } else if (d.action === "new_question" || ((d.action === "extend" || d.action === "refresh_topic") && state.forceNew)) {
    label = `<strong>New research prompt under:</strong> ${escapeHtml(d.topic_name)}`;
    if (d.action === "extend" || d.action === "refresh_topic") {
      toggleHtml = `<button type="button" class="btn secondary" id="routeOverrideBtn">Use suggested</button>`;
    }
  } else {
    label = `<strong>New topic:</strong> <input type="text" id="routeTopicInput" class="inline-topic-input" value="${escapeHtml(d.topic_name)}" aria-label="New topic name" />`;
  }

  els.routePreview.classList.remove("hidden");
  els.routePreview.innerHTML = `<div class="similar-item"><span>${label}</span>${toggleHtml}</div>`;

  const topicInput = document.getElementById("routeTopicInput");
  if (topicInput) {
    topicInput.addEventListener("input", () => {
      const val = topicInput.value.trim();
      d.topic_name = val;
      d.topic_slug = val
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "");
    });
  }

  const overrideBtn = document.getElementById("routeOverrideBtn");
  if (overrideBtn) {
    overrideBtn.addEventListener("click", () => {
      state.forceNew = !state.forceNew;
      renderRoutePreview();
    });
  }
}

async function updateRoutePreview() {
  const text = els.resPrompt.value.trim();
  if (text.length < 4) {
    state.routeDecision = null;
    renderRoutePreview();
    return;
  }
  try {
    state.routeDecision = await fetchJson("/api/research/route", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        prompt: text,
        active_question_id: state.currentQuestionId,
        provider: els.activeProfile.value === "thoth-cloud" ? "cloud" : "local",
        model: els.activeModel.value || null,
      }),
    });
    renderRoutePreview();
  } catch (_) {}
}

function syncActiveModels(preferredModel = null) {
  const profile = els.activeProfile.value;
  const models = state.modelsByProfile[profile] || [];
  els.activeModel.innerHTML = "";
  for (const m of models) {
    const opt = document.createElement("option");
    opt.value = m;
    opt.textContent = m;
    els.activeModel.appendChild(opt);
  }
  if (preferredModel && models.includes(preferredModel)) {
    els.activeModel.value = preferredModel;
  }
  if (els.resModelSummary) {
    els.resModelSummary.textContent = `${profile} · ${els.activeModel.value || "default"}`;
  }
}

async function loadResearchModels(preferredModel = null) {
  try {
    state.modelsByProfile = await fetchJson("/api/research/models");
  } catch (_) {}
  syncActiveModels(preferredModel);
}

function openResearchModal(presetExtend = false) {
  els.researchError.classList.add("hidden");
  state.forceNew = false;
  syncActiveModels(els.activeModel.value);
  if (presetExtend && state.currentQuestion) {
    state.routeDecision = {
      action: "extend",
      topic_id: state.currentQuestion.topic_id,
      topic_slug: state.currentQuestion.topic_slug,
      topic_name: state.currentQuestion.topic_name,
      question_id: state.currentQuestion.id,
      question: state.currentQuestion.question,
      paper_count: Object.keys(state.paperTitleMap).length,
    };
    renderRoutePreview();
  } else {
    state.routeDecision = null;
    els.routePreview.classList.add("hidden");
  }
  els.researchModal.classList.remove("hidden");
  els.resPrompt.focus();
}

els.resPrompt.addEventListener("input", () => {
  if (state.routeDecision && state.routeDecision.pinned) return;
  clearTimeout(state.routeTimer);
  state.routeTimer = setTimeout(updateRoutePreview, 300);
});

els.activeProfile.addEventListener("change", () => {
  localStorage.setItem("thoth.activeProfile", els.activeProfile.value);
  syncActiveModels();
  localStorage.setItem("thoth.activeModel", els.activeModel.value || "");
});
els.activeModel.addEventListener("change", () => {
  localStorage.setItem("thoth.activeModel", els.activeModel.value || "");
  if (els.resModelSummary) {
    els.resModelSummary.textContent = `${els.activeProfile.value} · ${els.activeModel.value || "default"}`;
  }
});
els.newResearchBtn.addEventListener("click", () => openResearchModal(false));
els.researchModalClose.addEventListener("click", () => els.researchModal.classList.add("hidden"));
els.researchModalBackdrop.addEventListener("click", () => els.researchModal.classList.add("hidden"));

els.researchForm.addEventListener("submit", async (e) => {
  e.preventDefault();
  els.researchError.classList.add("hidden");
  els.resSubmitBtn.disabled = true;

  try {
    const promptText = els.resPrompt.value.trim();
    if (!promptText) {
      throw new Error("Please enter what you want to research");
    }

    if (!state.routeDecision) {
      await updateRoutePreview();
    }
    const d = state.routeDecision || {
      action: "new_topic",
      topic_name: "General Research",
      topic_slug: null,
      question_id: null,
    };

    const isExtend = d.action === "extend" && !state.forceNew;
    const isRefresh = d.action === "refresh_topic" && !state.forceNew;
    const job = await fetchJson("/api/research/start", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        topic_name: d.topic_name,
        topic_slug: d.topic_slug || null,
        question_id: isExtend ? d.question_id : null,
        question: isExtend ? d.question : promptText,
        guidance: isExtend || isRefresh ? promptText : null,
        target_papers: Number(els.resTargetPapers.value) || 5,
        profile: els.activeProfile.value,
        model: els.activeModel.value || null,
        action: isRefresh ? "refresh_topic" : "research",
      }),
    });
    els.researchModal.classList.add("hidden");
    els.researchForm.reset();
    state.routeDecision = null;
    state.showLog = true;
    if (!isExtend) {
      state.pendingJobStartedAt = Date.now();
    }
    startPolling();
    await loadHealth();
    if (state.currentQuestionId) {
      await loadQuestionDetail(state.currentQuestionId);
    } else {
      els.liveProgress.classList.remove("hidden");
      els.liveProgress.innerHTML = `<div class="progress-row"><span class="progress-title"><span class="spinner" aria-hidden="true"></span><span><strong>Deep research started</strong> (${escapeHtml(job.profile)}: ${escapeHtml(job.topic_name)})</span></span></div>`;
    }
  } catch (err) {
    els.researchError.textContent = err.message;
    els.researchError.classList.remove("hidden");
  } finally {
    els.resSubmitBtn.disabled = false;
  }
});
