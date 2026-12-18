'use client';

import { invoke } from '@tauri-apps/api/core';
import { useEffect, useId, useState } from 'react';
import { Button } from '@/components/ui/button';

export function TranscriptionVocabulary() {
  const id = useId();
  const [text, setText] = useState('');
  const [saved, setSaved] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [message, setMessage] = useState('');

  useEffect(() => {
    if (saved !== undefined || error) return;
    let active = true;
    void invoke<string[]>('get_transcription_vocabulary')
      .then((phrases) => {
        if (!active) return;
        const value = phrases.join('\n');
        setText(value);
        setSaved(value);
      })
      .catch((reason) => {
        if (active) setError(String(reason));
      });
    return () => {
      active = false;
    };
  }, [saved, error]);

  async function save() {
    setSaving(true);
    setError('');
    setMessage('');
    try {
      const phrases = text
        .split(/\r?\n/)
        .map((phrase) => phrase.trim())
        .filter(Boolean);
      const canonical = await invoke<string[]>('set_transcription_vocabulary', { phrases });
      const value = canonical.join('\n');
      setSaved(value);
      setText(value);
      setMessage(canonical.length ? 'Vocabulary saved.' : 'Vocabulary cleared.');
    } catch (reason) {
      setError(String(reason));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="space-y-3 rounded-lg border p-4">
      <div>
        <label htmlFor={id} className="text-sm font-semibold">
          Transcription Vocabulary
        </label>
        <p id={`${id}-help`} className="mt-1 text-sm text-gray-600">
          Add one name or phrase per line to help Whisper and Parakeet recognize it. The list stays on this
          device.
        </p>
      </div>
      <textarea
        id={id}
        aria-describedby={`${id}-help`}
        className="w-full rounded-md border px-3 py-2 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500 disabled:bg-gray-50"
        value={text}
        rows={4}
        maxLength={10400}
        spellCheck={false}
        disabled={saved === undefined || saving}
        onChange={(event) => {
          setText(event.target.value);
          setMessage('');
        }}
      />
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {message && <output className="text-sm text-gray-600">{message}</output>}
      {saved === undefined && error ? (
        <Button
          size="sm"
          type="button"
          onClick={() => {
            setError('');
          }}
        >
          Retry
        </Button>
      ) : (
        <Button
          size="sm"
          type="button"
          disabled={saved === undefined || saving || text === saved}
          onClick={() => void save()}
        >
          {saving ? 'Saving…' : 'Save vocabulary'}
        </Button>
      )}
    </section>
  );
}
