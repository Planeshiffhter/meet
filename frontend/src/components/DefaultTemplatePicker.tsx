'use client';

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { TemplateInfo } from '@/hooks/meeting-details/useTemplates';
import { defaultTemplate, saveDefaultTemplate, templateGroup } from '@/lib/template-preference';

export function DefaultTemplatePicker() {
  const [templates, setTemplates] = useState<TemplateInfo[]>([]);
  const [selected, setSelected] = useState('');
  const [error, setError] = useState('');

  useEffect(() => {
    let active = true;
    invoke<TemplateInfo[]>('api_list_templates').then(items => {
      if (!active) return;
      setTemplates(items);
      setSelected(defaultTemplate(items));
    }).catch(() => {
      if (active) setError('Could not load templates. Try again in General settings.');
    });
    return () => { active = false; };
  }, []);

  function choose(id: string) {
    try {
      saveDefaultTemplate(id);
      setSelected(id);
      setError('');
    } catch {
      setError('Could not save your default template on this device.');
    }
  }

  return (
    <div className="w-full max-w-md space-y-1 text-sm">
      <label className="grid gap-1 font-medium">
        Default summary template
        <select className="w-full rounded-md border bg-background p-2 font-normal" value={selected}
          disabled={!templates.length} onChange={event => choose(event.currentTarget.value)}>
          {Array.from(new Set(templates.map(t => templateGroup(t.id)))).sort().map(group => (
            <optgroup key={group} label={group}>
              {templates.filter(t => templateGroup(t.id) === group).map(t => (
                <option key={t.id} value={t.id}>{t.name}</option>
              ))}
            </optgroup>
          ))}
        </select>
      </label>
      <p className="text-xs text-muted-foreground">You can choose a different template for each meeting.</p>
      {error && <p role="alert" className="text-destructive">{error}</p>}
    </div>
  );
}
