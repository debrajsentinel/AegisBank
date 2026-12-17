import { describe, expect, it } from 'vitest';
import { statementToCsv } from './statement';

const row = {
  reference: 'TR-123',
  kind: 'internal_transfer',
  status: 'posted',
  amountMinor: 120045,
  currency: 'USD',
  memo: 'Rent, "May"',
  createdAt: '2026-12-16T10:30:00Z',
  direction: 'outgoing',
};

describe('statementToCsv', () => {
  it('formats minor units and quotes commas and embedded quotes', () => {
    const csv = statementToCsv([row]);
    expect(csv).toContain('1200.45,USD,"Rent, ""May"""');
    expect(csv.split('\r\n')).toHaveLength(3);
  });

  it('neutralizes spreadsheet formula prefixes in untrusted text', () => {
    const csv = statementToCsv([{ ...row, memo: '=HYPERLINK("https://bad.example")' }]);
    expect(csv).toContain("'=HYPERLINK(\"\"https://bad.example\"\")");
  });

  it('keeps line breaks inside an escaped CSV cell', () => {
    const csv = statementToCsv([{ ...row, memo: 'first line\nsecond line' }]);
    expect(csv).toContain('"first line\nsecond line"');
  });
});
