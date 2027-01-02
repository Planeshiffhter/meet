'use client';

import { useEffect, useRef, useState } from 'react';

export interface MeetFeatureOpsProps {
  featureId: string;
  title: string;
  endpoint: string;
  aliasEndpoint: string;
  preparedOnly?: boolean;
  defaultCreatePayload: Record<string, unknown>;
  defaultPatchPayload: Record<string, unknown>;
}

interface Row {
  id: string;
  version: number;
  computed: unknown;
  degraded_mode: boolean;
}
type Mode = 'api_key' | 'bearer';
const base = process.env.NEXT_PUBLIC_MEET_OPS_API_URL || 'http://127.0.0.1:3100';

export function validatedBase(input: string) {
  const u = new URL(input);
  if (
    (u.protocol !== 'https:' && u.origin !== 'http://127.0.0.1:3100') ||
    u.username ||
    u.password ||
    u.pathname !== '/' ||
    u.search ||
    u.hash
  )
    throw new Error('Invalid operations server address.');
  return u.origin;
}

export async function readEvents(
  body: ReadableStream<Uint8Array>,
  onEvent: (id: string, frame: string) => void,
) {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let pending = '';
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) throw new Error('Connection closed. Reconnect to resume.');
      pending = (pending + decoder.decode(value, { stream: true })).replaceAll('\r\n', '\n');
      let boundary = pending.indexOf('\n\n');
      while (boundary >= 0) {
        const frame = pending.slice(0, boundary);
        pending = pending.slice(boundary + 2);
        const id = frame.match(/^id: (.+)$/m)?.[1];
        if (id && frame.includes('data: ')) onEvent(id, frame);
        boundary = pending.indexOf('\n\n');
      }
      if (pending.length > 262144) throw new Error('Event exceeds the display limit.');
    }
  } finally {
    await reader.cancel();
  }
}

export function MeetFeatureOpsClient(props: MeetFeatureOpsProps) {
  const [mode, setMode] = useState<Mode>('api_key');
  const [credential, setCredential] = useState('');
  const [revision, setRevision] = useState(0);
  function reset(value: string) {
    setCredential(value);
    setRevision((n) => n + 1);
  }
  return (
    <section className="p-6 max-w-5xl mx-auto space-y-4" aria-label={props.title}>
      <h2 className="text-xl font-semibold">{props.title}</h2>
      <p className="text-sm">
        Server {base} · {props.featureId}
      </p>
      <div className="flex flex-wrap items-end gap-3 rounded-lg border p-4">
        <label className="grid gap-1">
          Authentication
          <select
            className="border rounded p-2"
            value={mode}
            onChange={(e) => {
              setMode(e.target.value as Mode);
              reset('');
            }}
          >
            <option value="api_key">API key</option>
            <option value="bearer">Bearer token</option>
          </select>
        </label>
        <label className="grid gap-1 flex-1">
          Credential
          <input
            className="border rounded p-2"
            type="password"
            autoComplete="off"
            value={credential}
            onChange={(e) => reset(e.target.value)}
          />
        </label>
        <button type="button" className="rounded border px-3 py-2" onClick={() => reset('')}>
          Clear session
        </button>
      </div>
      {credential.trim() ? (
        <Workspace key={revision} {...props} mode={mode} credential={credential.trim()} />
      ) : (
        <p>Start the operations service and enter a credential to access tenant records.</p>
      )}
    </section>
  );
}

function Workspace({
  endpoint,
  preparedOnly,
  defaultCreatePayload,
  defaultPatchPayload,
  mode,
  credential,
}: MeetFeatureOpsProps & { mode: Mode; credential: string }) {
  const [createJson, setCreate] = useState(JSON.stringify(defaultCreatePayload, null, 2));
  const [patchJson, setPatch] = useState(JSON.stringify(defaultPatchPayload, null, 2));
  const [rows, setRows] = useState<Row[] | null>(null);
  const [error, setError] = useState('');
  const [status, setStatus] = useState('');
  const [busy, setBusy] = useState(false);
  const [events, setEvents] = useState<string[]>([]);
  const [watching, setWatching] = useState(false);
  const [streamError, setStreamError] = useState('');
  const pending = useRef<AbortController | null>(null);
  const stream = useRef<AbortController | null>(null);
  const cursor = useRef('');
  const retry = useRef<{ body: string; key: string } | null>(null);
  useEffect(
    () => () => {
      pending.current?.abort();
      stream.current?.abort();
    },
    [],
  );
  function headers() {
    const result = new Headers();
    result.set(
      mode === 'api_key' ? 'x-api-key' : 'authorization',
      mode === 'api_key' ? credential : `Bearer ${credential}`,
    );
    return result;
  }
  async function request(signal: AbortSignal, method: string, id?: string, body?: string) {
    const h = headers();
    if (body) h.set('content-type', 'application/json');
    if (method === 'POST' && body) {
      if (!retry.current || retry.current.body !== body) retry.current = { key: crypto.randomUUID(), body };
      h.set('idempotency-key', retry.current.key);
    }
    const res = await fetch(validatedBase(base) + endpoint + (id ? `/${encodeURIComponent(id)}` : ''), {
      method,
      headers: h,
      body,
      signal,
      redirect: 'error',
      credentials: 'omit',
      cache: 'no-store',
    });
    if (!res.ok) {
      if (res.status === 409) throw new Error('Conflict. Refresh before retrying.');
      throw new Error(`Operations request failed (HTTP ${res.status}).`);
    }
    return await res.json();
  }
  async function run(method: string, row?: Row) {
    if (pending.current) return;
    const controller = new AbortController();
    pending.current = controller;
    const timer = setTimeout(() => controller.abort(), 15000);
    setBusy(true);
    setError('');
    setStatus('');
    try {
      if (method !== 'GET') {
        const body =
          method === 'POST'
            ? JSON.stringify(JSON.parse(createJson))
            : method === 'PATCH'
              ? JSON.stringify({ expected_version: row?.version, payload: JSON.parse(patchJson) })
              : undefined;
        const result = await request(controller.signal, method, row?.id, body);
        if (method === 'DELETE' ? result.deleted !== true : !result.record?.id)
          throw new Error('Missing mutation receipt.');
        if (method === 'POST') retry.current = null;
        setStatus(
          method === 'DELETE'
            ? 'Record deleted.'
            : `Saved ${result.record.id} at version ${result.record.version}.`,
        );
      }
      const result = await request(controller.signal, 'GET');
      if (!Array.isArray(result.items)) throw new Error('Malformed record list.');
      setRows(result.items);
    } catch (e) {
      setRows(null);
      setError(
        controller.signal.aborted
          ? 'Request cancelled. Refresh to confirm the saved state.'
          : e instanceof Error
            ? e.message
            : 'Request failed.',
      );
    } finally {
      clearTimeout(timer);
      pending.current = null;
      setBusy(false);
    }
  }
  async function toggleStream() {
    if (stream.current) {
      stream.current.abort();
      return;
    }
    const controller = new AbortController();
    stream.current = controller;
    setWatching(true);
    setStreamError('');
    try {
      const h = headers();
      if (cursor.current) h.set('last-event-id', cursor.current);
      const res = await fetch(`${validatedBase(base)}${endpoint}/stream`, {
        signal: controller.signal,
        headers: h,
        credentials: 'omit',
        cache: 'no-store',
        redirect: 'error',
      });
      if (res.status === 409) {
        cursor.current = '';
        setEvents([]);
        throw new Error('Cursor expired. Reconnect for recent events.');
      }
      if (!res.ok || !res.body || !res.headers.get('content-type')?.startsWith('text/event-stream'))
        throw new Error(`Unable to subscribe (HTTP ${res.status}).`);
      await readEvents(res.body, (id, frame) => {
        cursor.current = id;
        setEvents((prev) => [frame, ...prev].slice(0, 25));
      });
    } catch (e) {
      if (!controller.signal.aborted) setStreamError(e instanceof Error ? e.message : 'Stream failed.');
    } finally {
      stream.current = null;
      setWatching(false);
    }
  }
  return (
    <div className="space-y-4">
      <div className="grid gap-4 md:grid-cols-2">
        <label className="grid gap-2">
          New record (JSON)
          <textarea
            className="border p-2 rounded font-mono text-sm"
            readOnly={preparedOnly}
            rows={8}
            value={createJson}
            onChange={(e) => setCreate(e.target.value)}
          />
        </label>
        <label className="grid gap-2">
          Replacement payload (JSON)
          <textarea
            className="border p-2 rounded font-mono text-sm"
            readOnly={preparedOnly}
            rows={8}
            value={patchJson}
            onChange={(e) => setPatch(e.target.value)}
          />
        </label>
      </div>
      <div className="flex flex-wrap gap-3">
        <button
          className="bg-blue-700 text-white rounded px-3 py-2"
          type="button"
          disabled={busy}
          onClick={() => run('POST')}
        >
          Create record
        </button>
        <button type="button" disabled={busy} onClick={() => run('GET')}>
          Refresh list
        </button>
        {busy && (
          <button type="button" onClick={() => pending.current?.abort()}>
            Cancel request
          </button>
        )}
        <button type="button" onClick={toggleStream}>
          {watching ? 'Stop events' : 'Watch events'}
        </button>
      </div>
      <output>{busy ? 'Working…' : status}</output>
      {error && <p role="alert">{error}</p>}
      {rows?.length === 0 && <p>No records in this workspace.</p>}
      {rows?.map((row) => (
        <article key={row.id} className="p-3 border rounded space-y-2">
          <p className="text-xs font-mono">
            {row.id} · v{row.version} {row.degraded_mode ? '· degraded' : ''}
          </p>
          <pre className="overflow-x-auto">{JSON.stringify(row.computed, null, 2)}</pre>
          <button type="button" className="mr-4 underline" disabled={busy} onClick={() => run('PATCH', row)}>
            Update v{row.version}
          </button>
          <button
            type="button"
            className="text-red-700 underline"
            disabled={busy}
            onClick={() => {
              if (window.confirm('Delete this record?')) void run('DELETE', row);
            }}
          >
            Delete
          </button>
        </article>
      ))}
      {streamError && <p role="alert">{streamError}</p>}
      {events.length > 0 && <pre className="overflow-x-auto bg-gray-100 p-3">{events.join('\n\n')}</pre>}
    </div>
  );
}
