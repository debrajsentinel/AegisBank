export interface StatementEntry {
  reference: string;
  kind: string;
  status: string;
  amountMinor: number;
  currency: string;
  memo: string;
  createdAt: string;
  direction: string;
}

function safeCell(value: string | number): string {
  let text = String(value);
  if (/^[\t\r\n ]*[=+@-]/.test(text)) text = `'${text}`;
  if (/[",\r\n]/.test(text)) text = `"${text.replaceAll('"', '""')}"`;
  return text;
}

function formatMinor(minor: number): string {
  if (!Number.isSafeInteger(minor)) throw new Error('The statement contains an invalid amount.');
  const sign = minor < 0 ? '-' : '';
  const absolute = Math.abs(minor);
  return `${sign}${Math.floor(absolute / 100)}.${String(absolute % 100).padStart(2, '0')}`;
}

export function statementToCsv(entries: StatementEntry[]): string {
  const header = ['Date', 'Reference', 'Type', 'Status', 'Direction', 'Amount', 'Currency', 'Memo'];
  const rows = entries.map((entry) => [
    entry.createdAt,
    entry.reference,
    entry.kind,
    entry.status,
    entry.direction,
    formatMinor(entry.amountMinor),
    entry.currency,
    entry.memo,
  ]);
  return [header, ...rows].map((row) => row.map(safeCell).join(',')).join('\r\n') + '\r\n';
}
