import type { MeetingSummary } from '@/types';

export const MAX_WEBHOOK_MARKDOWN_BYTES = 256 * 1024;

export function webhookDestination(endpoint: string): string | null {
  const value = endpoint.trim();
  if (new TextEncoder().encode(value).byteLength > 4096 || !value.startsWith('https://') || /[\s\\#]/u.test(value)) return null;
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
