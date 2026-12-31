import { readdirSync } from 'node:fs';
import { join } from 'node:path';
import Link from 'next/link';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

export default function MeetOpsHubPage() {
  const consoles = readdirSync(join(process.cwd(), 'src/app/meet-ops'), { withFileTypes: true })
    .filter(
      (entry) =>
        entry.isDirectory() &&
        /^r10-f(0[1-9]|[1-7][0-9]|80)$/.test(entry.name) &&
        readdirSync(join(process.cwd(), 'src/app/meet-ops', entry.name)).includes('page.tsx'),
    )
    .map((entry) => entry.name)
    .sort();
  return (
    <div className="h-screen overflow-y-auto pr-6 pb-12">
      <header className="max-w-5xl mx-auto px-6 pt-8">
        <h1 className="text-2xl font-semibold">Meet Operations</h1>
        <p className="mt-2">
          Save and validate the order of pipeline steps. Saving a definition does not start a recording.
        </p>
        {consoles.length > 0 && (
          <nav aria-label="Installed feature consoles" className="mt-3 flex gap-3 flex-wrap">
            {consoles.map((id) => (
              <Link className="underline" href={`/meet-ops/${id}`} key={id}>
                {id.toUpperCase()}
              </Link>
            ))}
          </nav>
        )}
      </header>
      <MeetFeatureOpsClient
        featureId="operations.pipelines"
        title="Pipeline definitions"
        endpoint="/api/v2/meet/pipelines"
        aliasEndpoint="/api/v2/meet/ops-pipelines"
        defaultCreatePayload={{ name: 'Local transcript', edges: [['Capture', 'Transcribe']] }}
        defaultPatchPayload={{
          name: 'Reviewed transcript',
          edges: [
            ['Capture', 'Transcribe'],
            ['Transcribe', 'Review'],
          ],
        }}
      />
    </div>
  );
}
