import type { MeetingSummary } from '@/types';

export const MAX_WEBHOOK_MARKDOWN_BYTES = 256 * 1024;

export function webhookDestination(endpoint: string): string | null {
  const value = endpoint.trim();
  if (new TextEncoder().encode(value).byteLength > 4096 || !value.startsWith('https://') || /[\s\\#\x00-\x1f\x7f]/u.test(value)) return null;
  const authority = value.slice('https://'.length).split(/[/?]/u, 1)[0];
  if (!authority || authority.includes('@')) return null;
  try {
    const url = new URL(value);
    return url.host && !url.username && !url.password ? url.host : null;
  } catch {
    return null;
  }
}

export function fallbackWebhookMarkdown(summary: MeetingSummary | null): string {
  if (typeof summary?.markdown === 'string' && summary.markdown.trim()) return summary.markdown;
  return Object.entries(summary ?? {}).flatMap(([key, section]) => {
    if (['MeetingName', '_section_order', 'summary_json', 'markdown'].includes(key)) return [];
    if (!section || typeof section !== 'object' || !('blocks' in section) || !Array.isArray(section.blocks)) return [];
    const items = section.blocks.flatMap((block: unknown) => {
      if (!block || typeof block !== 'object' || !('content' in block) || typeof block.content !== 'string') return [];
      return block.content.trim() ? [`- ${block.content}`] : [];
    });
    if (!items.length) return [];
    const heading = 'title' in section && typeof section.title === 'string' ? section.title : key;
    return [`## ${heading}\n\n${items.join('\n')}`];
  }).join('\n\n');
}

export function slackDestination(endpoint: string): string | null {
  const host = webhookDestination(endpoint);
  if (host !== 'hooks.slack.com' && host !== 'hooks.slack-gov.com') return null;
  const url = new URL(endpoint.trim());
  return !url.href.includes('?') && /^\/services(?:\/[a-zA-Z0-9_-]+){3}$/u.test(url.pathname) ? host : null;
}

export async function webhookPreview(
  editor: { isDirty: boolean; getMarkdown: (options: { fallbackToSaved: boolean }) => Promise<string> } | null,
  summary: MeetingSummary | null,
) {
  const markdown = await editor?.getMarkdown({ fallbackToSaved: !editor.isDirty });
  if (editor?.isDirty) return markdown ?? '';
  return markdown?.trim() ? markdown : fallbackWebhookMarkdown(summary);
}
