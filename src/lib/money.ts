export function formatMinor(amountMinor: number, currency = 'USD', locale = 'en-US'): string {
  if (!Number.isSafeInteger(amountMinor)) return '—';
  try {
    return new Intl.NumberFormat(locale, {
      style: 'currency', currency, minimumFractionDigits: 2, maximumFractionDigits: 2,
    }).format(amountMinor / 100);
  } catch {
    const sign = amountMinor < 0 ? '−' : '';
    const absolute = Math.abs(amountMinor);
    return `${sign}${currency} ${(Math.floor(absolute / 100)).toLocaleString(locale)}.${String(absolute % 100).padStart(2, '0')}`;
  }
}

export function formatDateTime(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value || 'Date unavailable';
  return new Intl.DateTimeFormat('en-US', {
    month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit',
  }).format(date);
}

export interface TransferInput {
  sourceAccountId: string;
  recipientAccountNumber: string;
  amount: string;
  memo: string;
}

export interface TransferValidation {
  valid: boolean;
  errors: Partial<Record<'sourceAccountId' | 'recipientAccountNumber' | 'amount' | 'memo', string>>;
  amountMinor?: number;
}

export function validateTransfer(input: TransferInput, availableMinor?: number): TransferValidation {
  const errors: TransferValidation['errors'] = {};
  if (!input.sourceAccountId) errors.sourceAccountId = 'Choose an account to transfer from.';
  const recipient = input.recipientAccountNumber.trim();
  if (!/^[A-Z0-9_-]{6,32}$/i.test(recipient)) errors.recipientAccountNumber = 'Enter a portfolio account number with 6–32 letters, digits, hyphens, or underscores.';
  const amountText = input.amount.trim();
  if (!/^(?:0|[1-9]\d*)(?:\.\d{1,2})?$/.test(amountText)) {
    errors.amount = 'Enter a positive amount with up to two decimal places.';
  }
  let amountMinor: number | undefined;
  if (!errors.amount) {
    const [whole, fraction = ''] = amountText.split('.');
    amountMinor = Number(whole) * 100 + Number(fraction.padEnd(2, '0'));
    if (!Number.isSafeInteger(amountMinor) || amountMinor <= 0) {
      errors.amount = 'Amount must be greater than zero and within the supported limit.';
      amountMinor = undefined;
    } else if (availableMinor !== undefined && amountMinor > availableMinor) {
      errors.amount = 'Amount exceeds the available balance.';
    }
  }
  if (input.memo.length > 240) errors.memo = 'Memo must be 240 characters or fewer.';
  return { valid: Object.keys(errors).length === 0, errors, amountMinor };
}
