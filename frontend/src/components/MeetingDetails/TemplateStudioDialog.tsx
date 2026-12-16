'use client';

import { useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import type { TemplateInfo } from '@/hooks/meeting-details/useTemplates';

type Format = 'paragraph' | 'list' | 'string';

interface Section {
  title: string;
  instruction: string;
  format: Format;
  item_format?: string;
  example_item_format?: string;
}

interface Template {
  name: string;
  description: string;
  sections: Section[];
}

type Draft = Omit<Template, 'sections'> & { sections: Array<Section & { key: number }> };

const blankSection: Section = { title: '', instruction: '', format: 'paragraph' };
const selectStyle = 'h-9 rounded-md border border-input bg-background px-3 text-sm focus-visible:outline focus-visible:outline-ring';

export function TemplateStudioDialog({
  templates,
  selectedTemplate,
  onSaved,
  onClose,
}: {
  templates: TemplateInfo[];
  selectedTemplate: string;
  onSaved: (template: TemplateInfo) => void;
  onClose: () => void;
}) {
  const nextKey = useRef(1);
  const [draft, setDraft] = useState<Draft>({
    name: '', description: '', sections: [{ ...blankSection, key: 0 }],
  });
  const [source, setSource] = useState(selectedTemplate);
  const [editId, setEditId] = useState<string | null>(null);
  const [openedReadOnly, setOpenedReadOnly] = useState(false);
  const [busy, setBusy] = useState(false);
  const [dirty, setDirty] = useState(false);

  const allowDiscard = () => !dirty || window.confirm('Discard the unsaved template changes?');

  function load(template: Template, id: string | null, readOnly = false, unsaved = false) {
    setDraft({
      ...template,
      sections: template.sections.map((section) => ({ ...section, key: nextKey.current++ })),
    });
    setEditId(id);
    setOpenedReadOnly(readOnly);
    setDirty(unsaved);
  }

  function update(updateDraft: (previous: Draft) => Draft) {
    setDraft(updateDraft);
    setDirty(true);
  }

  function updateSection(key: number, changes: Partial<Section>) {
    update((previous) => ({
      ...previous,
      sections: previous.sections.map((section) => section.key === key
        ? { ...section, ...changes } : section),
    }));
  }

  function moveSection(index: number, direction: -1 | 1) {
    update((previous) => {
      const sections = [...previous.sections];
      const target = index + direction;
      [sections[index], sections[target]] = [sections[target], sections[index]];
      return { ...previous, sections };
    });
  }

  async function run(action: () => Promise<void>, message: string) {
    setBusy(true);
    try {
      await action();
    } catch (error) {
      toast.error(typeof error === 'string' ? error : message);
    } finally {
      setBusy(false);
    }
  }

  function openSelected() {
    if (!source || !allowDiscard()) return;
    void run(async () => {
      const result = await invoke<{ template: Template; editable: boolean }>(
        'api_get_template_definition', { templateId: source },
      );
      load(result.template, result.editable ? source : null, !result.editable);
    }, 'Could not open the template');
  }

  function importTemplate() {
    if (!allowDiscard()) return;
    void run(async () => {
      const template = await invoke<Template | null>('api_import_template_definition');
      if (template) load(template, null, false, true);
    }, 'Could not import the template');
  }

  function definition(): Template {
    return {
      name: draft.name.trim(),
      description: draft.description.trim(),
      sections: draft.sections.map(({ title, instruction, format, item_format, example_item_format }) => ({
        title: title.trim(),
        instruction: instruction.trim(),
        format,
        item_format: item_format?.trim() || undefined,
        example_item_format: example_item_format?.trim() || undefined,
      })),
    };
  }

  function saveTemplate() {
    void run(async () => {
      const saved = await invoke<TemplateInfo>('api_save_template_definition', {
        templateId: editId,
        template: definition(),
      });
      setEditId(saved.id);
      setSource(saved.id);
      setOpenedReadOnly(false);
      setDirty(false);
      onSaved(saved);
      toast.success('Template saved and selected');
    }, 'Could not save the template');
  }

  function exportTemplate() {
    void run(async () => {
      const saved = await invoke<boolean>('api_export_template_definition', { template: definition() });
      if (saved) toast.success('Template JSON saved');
    }, 'Could not export the template');
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy && allowDiscard()) onClose(); }}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Summary Template Studio</DialogTitle>
          <DialogDescription>Choose the sections and instructions Meet uses to generate a summary.</DialogDescription>
        </DialogHeader>
        <fieldset disabled={busy} className="min-w-0 space-y-5">
          <div className="space-y-2">
            <Label htmlFor="template-library">Template library</Label>
            <div className="flex flex-wrap gap-2">
              <select id="template-library" value={source} onChange={(event) => setSource(event.target.value)}
                className={`${selectStyle} min-w-0 flex-1`}>
                <option value="" disabled>Select a template</option>
                {templates.map((template) => <option key={template.id} value={template.id}>{template.name}</option>)}
              </select>
              <Button variant="outline" disabled={!templates.some((template) => template.id === source)} onClick={openSelected}>Open</Button>
              <Button variant="outline" onClick={importTemplate}>Import JSON</Button>
              <Button variant="outline" onClick={() => {
                if (allowDiscard()) load({ name: '', description: '', sections: [blankSection] }, null);
              }}>New template</Button>
            </div>
          </div>
          {openedReadOnly && (
            <p className="text-sm text-muted-foreground">Save a copy to keep your changes to this template.</p>
          )}
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-2">
              <Label htmlFor="template-name">Name</Label>
              <Input id="template-name" value={draft.name}
                onChange={(event) => update((previous) => ({ ...previous, name: event.target.value }))} />
            </div>
            <div className="space-y-2">
              <Label htmlFor="template-description">Description</Label>
              <Input id="template-description" value={draft.description}
                onChange={(event) => update((previous) => ({ ...previous, description: event.target.value }))} />
            </div>
          </div>
          <div className="space-y-3">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-sm font-semibold">Summary sections</h3>
              <Button variant="outline" size="sm" onClick={() => {
                const section = { ...blankSection, key: nextKey.current++ };
                update((previous) => ({ ...previous, sections: [...previous.sections, section] }));
              }}><Plus /> Add section</Button>
            </div>
            {draft.sections.map((section, index) => (
              <fieldset key={section.key} className="min-w-0 space-y-3 rounded-lg border px-3 pb-3">
                <legend className="px-1 text-sm font-medium">Section {index + 1}</legend>
                <div className="flex flex-wrap justify-end gap-1">
                  <Button variant="ghost" size="icon" aria-label={`Move section ${index + 1} up`}
                    disabled={index === 0} onClick={() => moveSection(index, -1)}><ArrowUp /></Button>
                  <Button variant="ghost" size="icon" aria-label={`Move section ${index + 1} down`}
                    disabled={index === draft.sections.length - 1} onClick={() => moveSection(index, 1)}><ArrowDown /></Button>
                  <Button variant="ghost" size="icon" aria-label={`Remove section ${index + 1}`}
                    disabled={draft.sections.length === 1} onClick={() => update((previous) => ({
                      ...previous, sections: previous.sections.filter((item) => item.key !== section.key),
                    }))}><Trash2 /></Button>
                </div>
                <div className="grid gap-3 sm:grid-cols-[1fr_10rem]">
                  <div className="space-y-2">
                    <Label htmlFor={`section-title-${section.key}`}>Title</Label>
                    <Input id={`section-title-${section.key}`} value={section.title}
                      onChange={(event) => updateSection(section.key, { title: event.target.value })} />
                  </div>
                  <div className="space-y-2">
                    <Label htmlFor={`section-format-${section.key}`}>Format</Label>
                    <select id={`section-format-${section.key}`} value={section.format} className={`${selectStyle} w-full`}
                      onChange={(event) => updateSection(section.key, { format: event.target.value as Format })}>
                      <option value="paragraph">Paragraph</option>
                      <option value="list">List</option>
                      <option value="string">Short text</option>
                    </select>
                  </div>
                </div>
                <div className="space-y-2">
                  <Label htmlFor={`section-instructions-${section.key}`}>Instructions</Label>
                  <Textarea id={`section-instructions-${section.key}`} rows={2} value={section.instruction}
                    onChange={(event) => updateSection(section.key, { instruction: event.target.value })} />
                </div>
                {(section.format === 'list' || section.item_format || section.example_item_format) && (
                  <div className="space-y-2">
                    <Label htmlFor={`section-example-${section.key}`}>Item format (optional)</Label>
                    <Textarea id={`section-example-${section.key}`} rows={2}
                      value={section.item_format ?? section.example_item_format ?? ''}
                      onChange={(event) => updateSection(section.key, {
                        item_format: event.target.value, example_item_format: undefined,
                      })} />
                  </div>
                )}
              </fieldset>
            ))}
          </div>
          <div className="flex flex-wrap items-center justify-end gap-2">
            {busy && <span role="status" className="text-sm text-muted-foreground">Working…</span>}
            <Button variant="outline" onClick={exportTemplate}>Export JSON</Button>
            <Button onClick={saveTemplate}>{openedReadOnly ? 'Save a copy' : 'Save and use template'}</Button>
          </div>
        </fieldset>
      </DialogContent>
    </Dialog>
  );
}
