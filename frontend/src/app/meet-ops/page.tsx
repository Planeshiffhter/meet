'use client';

import React from 'react';
import Link from 'next/link';

const FEATURE_IDS = Array.from({ length: 80 }, (_, idx) => {
  const num = String(idx + 1).padStart(2, '0');
  return { id: `R10-F${num}`, href: `/meet-ops/r10-f${num}` };
});

export default function MeetOpsHubPage() {
  return (
    <main className="p-6 max-w-6xl mx-auto space-y-4">
      <h1 className="text-2xl font-semibold">Meet Operations — 80 Isolated Feature Consoles</h1>
      <p className="text-sm text-gray-600">
        Select an individual feature console (R10-F01 through R10-F80). Each route is backed by an
        isolated 1-feature-per-branch crate and authenticated API.
      </p>
      <div className="grid grid-cols-2 sm:grid-cols-4 md:grid-cols-8 gap-2">
        {FEATURE_IDS.map((f) => (
          <Link
            key={f.id}
            href={f.href}
            className="border rounded px-3 py-2 text-center text-sm font-mono hover:bg-gray-100"
          >
            {f.id}
          </Link>
        ))}
      </div>
    </main>
  );
}
