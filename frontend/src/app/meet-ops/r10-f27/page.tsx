'use client';

import { useState } from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';
import { auditPrecondition } from './checkpoint';

export default function F27OpsPage() {
  const [expected, setExpected] = useState('');
  const [error, setError] = useState('');
  const payload = {
    idp_protocol: 'oidc',
    scim_group: '',
    mapped_role: '',
    member_ids: [],
    prev_audit_hash: expected,
  };
  return (
    <section className="p-6 space-y-4">
      <h1>SCIM group audit</h1>
      <p>
        Use the tenant’s latest committed audit digest as the precondition for a write. Refresh the digest
        after a change. The database rejects stale links.
      </p>
      <form
        className="grid gap-3"
        onChange={() => {
          setExpected('');
          setError('');
        }}
        onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          try {
            setExpected(auditPrecondition(String(form.get('current')), form.has('initialize')));
            setError('');
          } catch {
            setExpected('');
            setError('Enter the latest 64-digit hexadecimal digest or initialize an empty audit chain.');
          }
        }}
      >
        <label>
          Latest audit digest <input name="current" autoComplete="off" maxLength={64} />
        </label>
        <label>
          <input type="checkbox" name="initialize" /> This workspace has no prior entries
        </label>
        <button type="submit">Prepare change</button>
      </form>
      {error && <p role="alert">{error}</p>}
      {expected && (
        <MeetFeatureOpsClient
          key={expected}
          featureId="R10-F27"
          title="SCIM mapping"
          endpoint="/api/v2/meet/sso-saml-oidc-scim-immutable-audit-log"
          aliasEndpoint="/api/v2/meet/r10-f27"
          defaultCreatePayload={payload}
          defaultPatchPayload={payload}
        />
      )}
    </section>
  );
}
