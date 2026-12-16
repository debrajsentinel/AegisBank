import { describe, expect, it } from 'vitest';
import { formatMinor, validateTransfer } from './money';

describe('formatMinor', () => {
  it('formats integer cents without floating-point rounding', () => {
    expect(formatMinor(120045, 'USD')).toBe('$1,200.45');
    expect(formatMinor(-5, 'USD')).toBe('-$0.05');
  });
  it('rejects unsafe numeric input for display', () => {
    expect(formatMinor(Number.NaN, 'USD')).toBe('—');
  });
});

describe('validateTransfer', () => {
  const base = { sourceAccountId: 'account-1', recipientAccountNumber: '12345678', amount: '10.05', memo: '' };
  it('converts a valid decimal amount into integer minor units', () => {
    expect(validateTransfer(base, 2000)).toMatchObject({ valid: true, amountMinor: 1005 });
    expect(validateTransfer({ ...base, recipientAccountNumber: 'AG4_ZbK9-2Lm' }, 2000).valid).toBe(true);
  });
  it('rejects malformed recipient and insufficient funds', () => {
    expect(validateTransfer({ ...base, recipientAccountNumber: '1234' }, 2000).valid).toBe(false);
    expect(validateTransfer({ ...base, amount: '20.01' }, 2000).errors.amount).toContain('available balance');
  });
  it('rejects zero, excess precision, and exponent notation', () => {
    for (const amount of ['0', '1.001', '1e3']) {
      expect(validateTransfer({ ...base, amount }, 500000).valid).toBe(false);
    }
  });
});
