(async () => {
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const check = (ok, message) => { if (!ok) throw new Error(message); };
  const rejects = async (promise) => {
    try { await promise; } catch { return; }
    throw new Error('Expected the operation to fail');
  };
  const until = async (read, label) => {
    for (let i = 0; i < 150; i++) {
      const result = read();
      if (result) return result;
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    throw new Error('Timed out waiting for ' + label + ' ' + location.pathname);
  };
  const button = text => [...document.querySelectorAll('button')].find(b => b.innerText.trim() === text);
  const report = result => fetch('/result', { method: 'POST', body: JSON.stringify(result) });
  try {
    check((await fetch('/seed', { method: 'POST' })).ok, 'Fixture setup failed');
    const templates = await invoke('api_list_templates');
    for (const prefix of ['engineering_', 'success_', 'education_']) {
      check(templates.filter(t => t.id.startsWith(prefix)).length >= 2, 'Missing pack ' + prefix);
    }
    const templateId = 'engineering_incident';
    const original = await invoke('api_get_template_definition', { templateId });
    check(!original.editable && original.template.name === 'Incident Review', 'Unexpected builtin');
    const template = original.template;
    template.sections.reverse();
    template.name = 'Synthetic incident';
    const copy = await invoke('api_save_template_definition', { templateId: null, template });
    const saved = await invoke('api_get_template_definition', { templateId: copy.id });
    check(saved.editable && saved.template.sections[0].title === 'Prevention', 'Template order lost');
    await rejects(invoke('api_save_template_definition', { templateId, template }));
    const question = 'When was the launch?';
    const result = await invoke('ask_meetings', { question, generate: true });
    check(!result.answer && result.notice.includes('Download'), 'Missing-model fallback');
    const source = result.sources.find(item => item.segmentId === 'late');
    check(result.sources.length === 2 && source.audioStartTime === 3599, 'Wrong timestamp or summary');
    const wrong = await invoke('api_get_transcript_source', { meetingId: 'm-1', segmentId: 'late' });
    check(wrong === null, 'Cross-meeting source leak');
    const payload = { meetingTitle: 'Edited title', summaryMarkdown: '## Reviewed' };
    const send = path => invoke('send_summary_webhook', { endpoint: 'https://127.0.0.1:19445/' + path, payload });
    check(await send('test') === 204, 'Delivery failed');
    await rejects(send('reject'));
    await rejects(send('redirect'));
    await rejects(invoke('send_summary_webhook', { endpoint: 'https://127.0.0.1:19445/extra',
      payload: { ...payload, transcript: 'Must stay private' } }));
    if (!button('Ask Meetings')) (await until(() => document.querySelector('button.top-20'), 'sidebar')).click();
    (await until(() => button('Ask Meetings'), 'Ask Meetings')).click();
    const field = await until(() => document.querySelector('input[aria-label="Question or keywords"]'), 'query');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, question);
    field.dispatchEvent(new Event('input', { bubbles: true }));
    (await until(() => !button('Find sources')?.disabled && button('Find sources'), 'search')).click();
    const link = await until(() => [...document.querySelectorAll('a')].find(a => a.innerText.includes('59:59')), 'source');
    check(link.href.includes('segment=late') && document.querySelector('a[href*="tab=summary"]'), 'Source links lost');
    link.click();
    await until(() => document.body.innerText.includes('Matched transcript excerpt') &&
      document.body.innerText.includes('Launch red kite'), 'excerpt after first 120 segments');
    const ops = await until(() => document.querySelector('a[href="/meet-ops"]'), 'operations link');
    ops.click();
    await until(() => location.pathname === '/meet-ops' && document.body.innerText.includes('Pipeline definitions') &&
      document.querySelector('input[type="password"]'), 'operations console');
    check(!button('Create record'), 'Unauthenticated editor was visible');
    await report('pass');
  } catch (error) {
    await report(String(error));
  }
})();
