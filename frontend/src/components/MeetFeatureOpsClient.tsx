'use client';

import React, { useCallback, useState } from 'react';

export interface MeetFeatureOpsProps {
  featureId: string;
  title: string;
  endpoint: string;
  aliasEndpoint: string;
  defaultCreatePayload: Record<string, unknown>;
  defaultPatchPayload: Record<string, unknown>;
}

interface MeetOpsRecord {
  id: string;
  version: number;
  state_checksum: string;
  degraded_mode: boolean;
  updated_at: string;
  computed?: Record<string, unknown>;
}

type AuthMode = 'bearer' | 'api_key';

const DEFAULT_API_BASE =
  process.env.NEXT_PUBLIC_MEET_OPS_API_URL || 'http://127.0.0.1:3100';

export function MeetFeatureOpsClient({
  featureId,
  title,
  endpoint,
  aliasEndpoint,
  defaultCreatePayload,
  defaultPatchPayload,
}: MeetFeatureOpsProps) {
  const [apiBase, setApiBase] = useState(DEFAULT_API_BASE);
  const [authMode, setAuthMode] = useState<AuthMode>('api_key');
  const [credential, setCredential] = useState('');
  const [createJson, setCreateJson] = useState(
    JSON.stringify(defaultCreatePayload, null, 2)
  );
  const [patchJson, setPatchJson] = useState(
    JSON.stringify(defaultPatchPayload, null, 2)
  );
  const [records, setRecords] = useState<MeetOpsRecord[]>([]);
  const [sseLog, setSseLog] = useState<string>('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const buildHeaders = useCallback(
    (includeIdempotency?: boolean): Record<string, string> => {
      const headers: Record<string, string> = {
        'Content-Type': 'application/json',
      };
      if (credential.trim()) {
        if (authMode === 'bearer') {
          headers.Authorization = `Bearer ${credential.trim()}`;
        } else {
          headers['x-api-key'] = credential.trim();
        }
      }
      if (includeIdempotency) {
        headers['Idempotency-Key'] = `${featureId.toLowerCase()}-${Date.now()}`;
      }
      return headers;
    },
    [authMode, credential, featureId]
  );

  const fetchRecords = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await fetch(`${apiBase}${endpoint}`, {
        method: 'GET',
        headers: buildHeaders(false),
      });
      const data = await res.json();
      if (!res.ok) {
        throw new Error(data.message || data.error || `HTTP ${res.status}`);
      }
      setRecords(Array.isArray(data.items) ? data.items : []);
      setStatusMessage(`Loaded ${Array.isArray(data.items) ? data.items.length : 0} record(s).`);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load records');
    } finally {
      setLoading(false);
    }
  }, [apiBase, buildHeaders, endpoint]);

  const handleCreate = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const parsed = JSON.parse(createJson);
      const res = await fetch(`${apiBase}${endpoint}`, {
        method: 'POST',
        headers: buildHeaders(true),
        body: JSON.stringify(parsed),
      });
      const data = await res.json();
      if (!res.ok) {
        throw new Error(data.message || data.error || `HTTP ${res.status}`);
      }
      setStatusMessage(`Created record ${data.record?.id ?? ''}`);
      await fetchRecords();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setLoading(false);
    }
  }, [apiBase, buildHeaders, createJson, endpoint, fetchRecords]);

  const handlePatch = useCallback(
    async (record: MeetOpsRecord) => {
      setLoading(true);
      setError(null);
      try {
        const parsed = JSON.parse(patchJson);
        const res = await fetch(`${apiBase}${endpoint}/${record.id}`, {
          method: 'PATCH',
          headers: buildHeaders(false),
          body: JSON.stringify({
            expected_version: record.version,
            payload: parsed,
          }),
        });
        const data = await res.json();
        if (!res.ok) {
          throw new Error(data.message || data.error || `HTTP ${res.status}`);
        }
        setStatusMessage(`Updated ${record.id} to v${data.record?.version ?? record.version + 1}`);
        await fetchRecords();
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Patch failed');
      } finally {
        setLoading(false);
      }
    },
    [apiBase, buildHeaders, endpoint, fetchRecords, patchJson]
  );

  const handleDelete = useCallback(
    async (id: string) => {
      setLoading(true);
      setError(null);
      try {
        const res = await fetch(`${apiBase}${endpoint}/${id}`, {
          method: 'DELETE',
          headers: buildHeaders(false),
        });
        const data = await res.json();
        if (!res.ok) {
          throw new Error(data.message || data.error || `HTTP ${res.status}`);
        }
        setStatusMessage(`Deleted record ${id}`);
        await fetchRecords();
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Delete failed');
      } finally {
        setLoading(false);
      }
    },
    [apiBase, buildHeaders, endpoint, fetchRecords]
  );

  const handleFetchStream = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await fetch(`${apiBase}${endpoint}/stream`, {
        method: 'GET',
        headers: buildHeaders(false),
      });
      const text = await res.text();
      if (!res.ok) {
        throw new Error(text || `HTTP ${res.status}`);
      }
      setSseLog(text || 'No CloudEvents emitted yet.');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Stream fetch failed');
    } finally {
      setLoading(false);
    }
  }, [apiBase, buildHeaders, endpoint]);

  return (
    <main className="p-6 max-w-5xl mx-auto space-y-6" aria-label={`${featureId} Operations Console`}>
      <header className="space-y-1">
        <p className="text-xs font-mono text-gray-500">
          {featureId} · {endpoint} (alias: {aliasEndpoint})
        </p>
        <h1 className="text-2xl font-semibold">{title}</h1>
      </header>

      <section className="grid grid-cols-1 md:grid-cols-3 gap-3 p-4 border rounded-lg">
        <label className="flex flex-col text-sm gap-1">
          <span>API Base URL</span>
          <input
            className="border rounded px-2 py-1 text-sm"
            value={apiBase}
            onChange={(e) => setApiBase(e.target.value)}
          />
        </label>
        <label className="flex flex-col text-sm gap-1">
          <span>Auth Mode</span>
          <select
            className="border rounded px-2 py-1 text-sm"
            value={authMode}
            onChange={(e) => setAuthMode(e.target.value as AuthMode)}
          >
            <option value="api_key">API Key (x-api-key)</option>
            <option value="bearer">Bearer Token (Authorization)</option>
          </select>
        </label>
        <label className="flex flex-col text-sm gap-1">
          <span>Credential</span>
          <input
            type="password"
            className="border rounded px-2 py-1 text-sm"
            placeholder="Enter verified API key or JWT"
            value={credential}
            onChange={(e) => setCredential(e.target.value)}
          />
        </label>
      </section>

      {error && (
        <div role="alert" className="p-3 rounded bg-red-50 border border-red-200 text-red-700 text-sm">
          {error}
        </div>
      )}
      {statusMessage && (
        <div role="status" className="p-3 rounded bg-green-50 border border-green-200 text-green-700 text-sm">
          {statusMessage}
        </div>
      )}

      <section className="grid grid-cols-1 md:grid-cols-2 gap-4">
        <div className="space-y-2">
          <label className="block text-sm font-medium">Create Payload (POST)</label>
          <textarea
            rows={10}
            className="w-full font-mono text-xs border rounded p-2"
            value={createJson}
            onChange={(e) => setCreateJson(e.target.value)}
          />
          <div className="flex gap-2">
            <button
              type="button"
              disabled={loading}
              onClick={handleCreate}
              className="px-3 py-1.5 rounded bg-blue-600 text-white text-sm disabled:opacity-50"
            >
              {loading ? 'Working...' : 'Create Record'}
            </button>
            <button
              type="button"
              disabled={loading}
              onClick={fetchRecords}
              className="px-3 py-1.5 rounded border text-sm disabled:opacity-50"
            >
              Refresh List
            </button>
            <button
              type="button"
              disabled={loading}
              onClick={handleFetchStream}
              className="px-3 py-1.5 rounded border text-sm disabled:opacity-50"
            >
              Load SSE Events
            </button>
          </div>
        </div>

        <div className="space-y-2">
          <label className="block text-sm font-medium">Patch Payload (Optimistic Lock PATCH)</label>
          <textarea
            rows={10}
            className="w-full font-mono text-xs border rounded p-2"
            value={patchJson}
            onChange={(e) => setPatchJson(e.target.value)}
          />
        </div>
      </section>

      <section className="space-y-2">
        <h2 className="text-lg font-medium">Persisted Records ({records.length})</h2>
        {records.length === 0 ? (
          <p className="text-sm text-gray-500">No records loaded yet.</p>
        ) : (
          <ul className="space-y-2">
            {records.map((rec) => (
              <li key={rec.id} className="p-3 border rounded flex flex-col gap-2">
                <div className="flex items-center justify-between text-xs font-mono">
                  <span>
                    {rec.id} · v{rec.version} · {rec.degraded_mode ? 'DEGRADED' : 'HEALTHY'}
                  </span>
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() => handlePatch(rec)}
                      className="px-2 py-1 border rounded text-xs"
                    >
                      Patch v{rec.version}
                    </button>
                    <button
                      type="button"
                      onClick={() => handleDelete(rec.id)}
                      className="px-2 py-1 border border-red-300 text-red-700 rounded text-xs"
                    >
                      Delete
                    </button>
                  </div>
                </div>
                <pre className="text-xs bg-gray-50 p-2 rounded overflow-x-auto">
                  {JSON.stringify(rec.computed ?? rec, null, 2)}
                </pre>
              </li>
            ))}
          </ul>
        )}
      </section>

      {sseLog && (
        <section className="space-y-2">
          <h2 className="text-lg font-medium">CloudEvents SSE Stream</h2>
          <pre className="text-xs bg-gray-900 text-gray-100 p-3 rounded overflow-x-auto">
            {sseLog}
          </pre>
        </section>
      )}
    </main>
  );
}
