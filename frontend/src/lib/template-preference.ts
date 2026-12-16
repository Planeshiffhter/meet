const key = 'meet.summary.defaultTemplate';
export const STANDARD_TEMPLATE = 'standard_meeting';

export function defaultTemplate(templates?: readonly { id: string }[]): string {
  try {
    const id = localStorage.getItem(key);
    if (id && (!templates || templates.some(template => template.id === id))) return id;
  } catch {
    // Storage can be unavailable in a restricted webview.
  }
  return STANDARD_TEMPLATE;
}

export function saveDefaultTemplate(id: string) {
  localStorage.setItem(key, id);
}

export function templateGroup(id: string): string {
  if (id.startsWith('engineering_')) return 'Engineering';
  if (id.startsWith('success_')) return 'Customer Success';
  if (id.startsWith('education_')) return 'Education';
  return 'General and custom';
}
