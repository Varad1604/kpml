import { useState } from 'react';
import { api } from '../../api';
import { useAuth } from '../../auth/AuthContext';
import { can } from '../../auth/permissions';
import { useWrite } from '../../hooks/useWrite';
import type { ReceivingVisit } from '../../domain/types';
import { formatDateTime } from '../../lib/format';
import { Button } from '../../components/ui/Button';
import { TextAreaField } from '../../components/ui/Field';
import { Alert } from '../../components/ui/States';
import { WriteError } from '../../components/ui/WriteError';

/**
 * Round 10 R9-1: an official GRN submitted over a handwritten GRN waits for approval.
 * Everyone who can see the truck sees that it is waiting; a Document Authority (or Head Office)
 * other than the person who asked sees Approve / Reject. The server enforces the same rules.
 */
export function GrnReplacementPanel({ v, onDecided, onReload, className }: {
  v: ReceivingVisit; onDecided: (updated: ReceivingVisit) => void; onReload?: () => void; className?: string;
}) {
  const { user } = useAuth();
  const [note, setNote] = useState('');
  const w = useWrite();
  const pending = v.pendingGrnReplacement;
  if (!pending) return null;
  const approver = can(user, 'erp.plant_head_approval');
  const ownRequest = !!user && user.id === pending.requestedById;
  const reason = note.trim();
  const validReason = reason.length >= 10 && reason.length <= 300;

  async function decide(decision: 'approve' | 'reject') {
    const res = await w.run(`grn-${decision}`, (key) => api.decideGrnReplacement(v.id,
      { decision, note: reason }, { idempotencyKey: key, expectedVersion: v.version }),
      { decision, note: reason, version: v.version });
    if (res.ok) { setNote(''); onDecided(res.data); }
  }

  return (
    <Alert tone="warning" title="Official GRN waiting for approval" className={className}>
      <p>
        GRN No. <span className="font-mono">{pending.officialGrnRef}</span> is to replace handwritten GRN{' '}
        <span className="font-mono">{v.handwrittenGrnRef}</span>. Asked by {pending.requestedBy}
        {pending.requestedAt ? <> · <span className="font-mono">{formatDateTime(pending.requestedAt)}</span></> : null}.
      </p>
      <p>Reason: {pending.reason}</p>
      {approver && ownRequest && <p>You asked for this change, so another Document Authority must approve it.</p>}
      {!approver && <p>A Document Authority must approve it before it counts.</p>}
      {approver && !ownRequest && (
        <div className="mt-3 flex flex-col gap-3">
          <WriteError error={w.error} onReload={onReload} />
          <TextAreaField label="Decision reason" required rows={2} maxLength={300} value={note}
            onChange={(event) => setNote(event.target.value)} hint="Required, 10–300 characters. Saved with the decision." />
          <div className="flex flex-wrap gap-2">
            <Button size="sm" onClick={() => void decide('approve')} loading={w.busy === 'grn-approve'} disabled={!!w.busy || !validReason}>Approve official GRN</Button>
            <Button size="sm" variant="secondary" onClick={() => void decide('reject')} loading={w.busy === 'grn-reject'} disabled={!!w.busy || !validReason}>Reject</Button>
          </div>
        </div>
      )}
    </Alert>
  );
}
