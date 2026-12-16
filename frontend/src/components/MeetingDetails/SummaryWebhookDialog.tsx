'use client';

import React, { useId, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Webhook } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from '@/components/ui/dialog';
import { MAX_WEBHOOK_MARKDOWN_BYTES, slackDestination, webhookDestination } from '@/lib/summary-webhook';

interface SummaryWebhookDialogProps {
  meetingTitle: string;
  readMarkdown: () => Promise<string>;
}

function deliveryError(error: unknown): string {
  if (typeof error === 'string' && /^The webhook returned HTTP [1-5][0-9]{2}\. Check your workflow before retrying\.$/u.test(error)) {
    return error;
  }
  return 'Delivery could not be confirmed. Check your workflow before retrying.';
}

export function SummaryWebhookDialog({ meetingTitle, readMarkdown }: SummaryWebhookDialogProps) {
  const endpointId = useId();
  const titleId = useId();
  const summaryId = useId();
  const [open, setOpen] = useState(false);
  const [loading, setLoading] = useState(false);
  const [sending, setSending] = useState(false);
  const [slack, setSlack] = useState(false);
  const [endpoint, setEndpoint] = useState('');
  const [title, setTitle] = useState('');
  const [markdown, setMarkdown] = useState('');
  const [error, setError] = useState<string | null>(null);
  const previewVersion = useRef(0);
  const sendInFlight = useRef(false);
  const destination = slack ? slackDestination(endpoint) : webhookDestination(endpoint);
  const encoder = new TextEncoder();
  const exceedsLimit = encoder.encode(markdown).byteLength > MAX_WEBHOOK_MARKDOWN_BYTES
    || encoder.encode(title).byteLength > 4096
    || (slack && Array.from(title).length + 2 + Array.from(markdown).length > 3000);
  const canSend = Boolean(destination && title.trim() && markdown.trim() && !exceedsLimit && !loading && !sending);

  async function changeOpen(next: boolean) {
    if (sendInFlight.current) return;
    const version = ++previewVersion.current;
    setError(null);
    setSlack(false);
    setEndpoint('');
    setTitle(next ? meetingTitle : '');
    setMarkdown('');
    setOpen(next);
    setLoading(next);
    if (!next) return;

    try {
      const preview = await readMarkdown();
      if (version === previewVersion.current) {
        setMarkdown(preview);
        if (!preview.trim()) setError('The summary preview is empty.');
      }
    } catch {
      if (version === previewVersion.current) setError('Could not open the summary preview.');
    } finally {
      if (version === previewVersion.current) setLoading(false);
    }
  }

  async function send() {
    if (!canSend || sendInFlight.current) return;
    sendInFlight.current = true;
    setSending(true);
    setError(null);
    try {
      const status = await invoke<number>('send_summary_webhook', {
        endpoint: endpoint.trim(),
        payload: { meetingTitle: title, summaryMarkdown: markdown },
        ...(slack ? { format: 'slack' } : {}),
      });
      sendInFlight.current = false;
      void changeOpen(false);
      toast.success(`Summary sent to the webhook (HTTP ${status}).`);
    } catch (err) {
      setError(deliveryError(err));
    } finally {
      sendInFlight.current = false;
      setSending(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { void changeOpen(next); }}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" title="Send summary to webhook" aria-label="Send summary to webhook">
          <Webhook />
          <span className="hidden @[40rem]:inline">Webhook</span>
        </Button>
      </DialogTrigger>
      <DialogContent className="max-h-[90vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Send summary to webhook</DialogTitle>
          <DialogDescription>
            Review the title and Markdown before sending them to an external service.
            Meet does not attach the recording or transcript. Edits here do not change your saved summary.
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-3">
          <label className="grid gap-1 text-sm">
            Delivery format
            <select className="rounded border bg-background p-2" value={slack ? 'slack' : 'generic'}
              disabled={sending} onChange={event => {
                setSlack(event.currentTarget.value === 'slack');
                setEndpoint('');
                setError(null);
              }}>
              <option value="generic">Generic JSON</option>
              <option value="slack">Slack incoming webhook</option>
            </select>
          </label>
          {slack && <p className="text-sm">Slack receives the title and summary as plain text, up to 3,000 characters including two line breaks.</p>}
          <label htmlFor={endpointId} className="grid gap-1 text-sm">
            HTTPS webhook URL
            <input
              id={endpointId} type="password" autoComplete="off" maxLength={4096}
              className="rounded border p-2" value={endpoint} disabled={sending}
              onChange={(event) => setEndpoint(event.currentTarget.value)}
            />
          </label>
          {destination && <p className="break-all text-sm">Send to: <strong>{destination}</strong></p>}
          {endpoint.trim() && !destination && <p className="text-sm text-red-700">{slack ? 'Enter a Slack incoming webhook URL.' : 'Enter a valid HTTPS webhook URL.'}</p>}
          <label htmlFor={titleId} className="grid gap-1 text-sm">
            Meeting title
            <input id={titleId} className="rounded border p-2" value={title} disabled={sending || loading}
              onChange={(event) => setTitle(event.currentTarget.value)} />
          </label>
          <label htmlFor={summaryId} className="grid gap-1 text-sm">
            Summary Markdown
            <textarea id={summaryId} rows={8} className="rounded border p-2 font-mono"
              value={markdown} disabled={sending || loading} placeholder={loading ? 'Loading preview…' : ''}
              onChange={(event) => setMarkdown(event.currentTarget.value)} />
          </label>
          {exceedsLimit && <p role="alert" className="text-sm text-red-700">The title or summary is too large to send.</p>}
          {error && <p role="alert" className="text-sm text-red-700">{error}</p>}
        </div>
        <DialogFooter>
          <Button variant="outline" disabled={sending} onClick={() => { void changeOpen(false); }}>Cancel</Button>
          <Button disabled={!canSend} onClick={() => { void send(); }}>{sending ? 'Sending…' : 'Send summary'}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
