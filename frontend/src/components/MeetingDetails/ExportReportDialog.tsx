'use client';

import { useMemo, useState } from 'react';
import { Copy, FileDown, Mail, Printer } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { Textarea } from '@/components/ui/textarea';
import {
  buildBrandedReportHtml,
  buildBrandedReportMarkdown,
  buildFollowUpEmail,
  buildMailtoUrl,
  sanitizeFilename,
} from '@/lib/export-utils';
import { openMeetingFollowUp, saveMeetingExport } from '@/lib/meeting-export-files';

export type ExportReportTab = 'report' | 'email';

interface Branding {
  brandName: string;
  preparedBy: string;
  accentColor: string;
}

const BRANDING_KEY = 'meet.export.branding';
const DEFAULT_BRANDING = { brandName: '', preparedBy: '', accentColor: '#2563eb' };

function readBranding(): Branding {
  try {
    const stored = JSON.parse(localStorage.getItem(BRANDING_KEY) ?? 'null') as Partial<Branding> | null;
    return {
      brandName: typeof stored?.brandName === 'string' ? stored.brandName : '',
      preparedBy: typeof stored?.preparedBy === 'string' ? stored.preparedBy : '',
      accentColor: typeof stored?.accentColor === 'string' && /^#[a-f0-9]{6}$/i.test(stored.accentColor)
        ? stored.accentColor : DEFAULT_BRANDING.accentColor,
    };
  } catch {
    return DEFAULT_BRANDING;
  }
}

interface ExportReportDialogProps {
  meetingTitle: string;
  meetingCreatedAt: string;
  summaryMarkdown: string;
  initialTab: ExportReportTab;
  onClose: () => void;
}

export function ExportReportDialog({
  meetingTitle,
  meetingCreatedAt,
  summaryMarkdown,
  initialTab,
  onClose,
}: ExportReportDialogProps) {
  const [branding, setBranding] = useState(readBranding);
  const [saving, setSaving] = useState(false);
  const [openingMail, setOpeningMail] = useState(false);
  const [editedSubject, setEditedSubject] = useState<string>();
  const [editedBody, setEditedBody] = useState<string>();
  const date = new Date(meetingCreatedAt);
  const meetingDate = Number.isNaN(date.getTime()) ? '' : date.toLocaleDateString(undefined, { dateStyle: 'long' });
  const { brandName, preparedBy, accentColor } = branding;

  const draft = useMemo(() => buildFollowUpEmail({
    meetingTitle,
    meetingDate,
    summaryMarkdown,
    brandName,
    senderName: preparedBy,
  }), [meetingTitle, meetingDate, summaryMarkdown, brandName, preparedBy]);
  const subject = editedSubject ?? draft.subject;
  const body = editedBody ?? draft.body;
  const mailtoUrl = editedSubject === undefined && editedBody === undefined
    ? draft.mailtoUrl
    : buildMailtoUrl(subject, body);

  function updateBranding<K extends keyof Branding>(field: K, value: Branding[K]) {
    const updated = { ...branding, [field]: value };
    setBranding(updated);
    try {
      localStorage.setItem(BRANDING_KEY, JSON.stringify(updated));
    } catch {
      // This export can still use the current brand settings.
    }
  }

  async function saveReport(format: 'html' | 'md', openAfterSave = false) {
    setSaving(true);
    try {
      const options = { meetingTitle, meetingDate, summaryMarkdown, ...branding };
      const content = format === 'html' ? buildBrandedReportHtml(options) : buildBrandedReportMarkdown(options);
      const result = await saveMeetingExport(format, sanitizeFilename(`${meetingTitle} report`, format), content, openAfterSave);
      if (result === 'opened') {
        toast.success('Report saved. Use your browser’s Print menu to save as PDF.');
      } else if (result === 'open_failed') {
        toast.warning('Report saved. Open the HTML file in your browser to print it.');
      } else if (result === 'saved') {
        toast.success('Report saved');
      }
    } catch {
      toast.error('Could not save the report. Choose a writable location and try again.');
    } finally {
      setSaving(false);
    }
  }

  async function copyEmail() {
    try {
      await navigator.clipboard.writeText(`Subject: ${subject}\n\n${body}`);
      toast.success('Follow-up email copied');
    } catch {
      toast.error('Could not copy the draft. You can select and copy the subject and message.');
    }
  }

  async function openMailClient() {
    if (!mailtoUrl) return;
    setOpeningMail(true);
    try {
      await openMeetingFollowUp(mailtoUrl);
    } catch {
      toast.error('Could not open your mail app. You can copy the draft instead.');
    } finally {
      setOpeningMail(false);
    }
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open && !saving) onClose(); }}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Share meeting summary</DialogTitle>
          <DialogDescription>{meetingTitle}</DialogDescription>
        </DialogHeader>
        <Tabs defaultValue={initialTab}>
          <TabsList className="grid w-full grid-cols-2">
            <TabsTrigger value="report">Branded report</TabsTrigger>
            <TabsTrigger value="email">Follow-up email</TabsTrigger>
          </TabsList>
          <TabsContent value="report" className="space-y-4 pt-2">
            <div className="grid gap-4 sm:grid-cols-2">
              <div className="space-y-2">
                <Label htmlFor="export-brand-name">Company or brand</Label>
                <Input id="export-brand-name" value={brandName} maxLength={120}
                  onChange={(event) => updateBranding('brandName', event.target.value)} />
              </div>
              <div className="space-y-2">
                <Label htmlFor="export-prepared-by">Prepared by</Label>
                <Input id="export-prepared-by" value={preparedBy} maxLength={120}
                  onChange={(event) => updateBranding('preparedBy', event.target.value)} />
              </div>
            </div>
            <div className="flex items-center gap-3">
              <Label htmlFor="export-accent-color">Accent color</Label>
              <input id="export-accent-color" type="color" value={accentColor}
                className="h-9 w-12 cursor-pointer rounded border p-1"
                onChange={(event) => updateBranding('accentColor', event.target.value)} />
            </div>
            <p className="text-sm text-muted-foreground">
              To save a PDF, open the HTML report for printing and use your browser’s Print menu.
            </p>
            <div className="flex flex-wrap gap-2">
              <Button variant="outline" disabled={saving} onClick={() => void saveReport('html')}>
                <FileDown /> Save HTML
              </Button>
              <Button variant="outline" disabled={saving} onClick={() => void saveReport('md')}>
                <FileDown /> Save Markdown
              </Button>
              <Button disabled={saving} onClick={() => void saveReport('html', true)}>
                <Printer /> Open for printing
              </Button>
            </div>
          </TabsContent>
          <TabsContent value="email" className="space-y-4 pt-2">
            <div className="space-y-2">
              <Label htmlFor="follow-up-subject">Subject</Label>
              <Input id="follow-up-subject" value={subject}
                onChange={(event) => setEditedSubject(event.target.value)} />
            </div>
            <div className="space-y-2">
              <Label htmlFor="follow-up-body">Message</Label>
              <Textarea id="follow-up-body" rows={10} value={body}
                onChange={(event) => setEditedBody(event.target.value)} />
            </div>
            {!mailtoUrl && (
              <p className="text-sm text-muted-foreground" role="status">
                This draft is too long to open in a mail app. Copy the full draft instead.
              </p>
            )}
            <div className="flex flex-wrap justify-end gap-2">
              <Button variant="outline" onClick={() => void copyEmail()}><Copy /> Copy email</Button>
              <Button disabled={!mailtoUrl || openingMail} onClick={() => void openMailClient()}>
                <Mail /> Open in mail app
              </Button>
            </div>
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}
