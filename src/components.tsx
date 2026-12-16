import type { ReactNode } from 'react';
import { ArrowDownLeft, ArrowUpRight, CircleAlert, LoaderCircle, ShieldCheck } from 'lucide-react';
import type { Transaction } from './lib/api';
import { formatDateTime, formatMinor } from './lib/money';

export function BrandMark({ small = false }: { small?: boolean }) {
  return <span className={`brand-mark${small ? ' brand-mark--small' : ''}`} aria-hidden="true"><span /><i /></span>;
}

export function PortfolioNotice() {
  return <div className="portfolio-notice"><ShieldCheck size={14} strokeWidth={1.8} aria-hidden="true" /><span>Portfolio environment · synthetic USD funds · no external bank connection.</span></div>;
}

export function LoadingState({ label = 'Loading your information' }: { label?: string }) {
  return <div className="state-panel" role="status"><LoaderCircle className="spin" size={21} aria-hidden="true" /><span>{label}</span></div>;
}

export function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return <div className="state-panel state-panel--error" role="alert"><CircleAlert size={20} aria-hidden="true" /><div><strong>We couldn’t load this information.</strong><p>{message}</p>{onRetry && <button className="text-button" onClick={onRetry}>Try again</button>}</div></div>;
}

export function EmptyState({ title, description, action }: { title: string; description: string; action?: ReactNode }) {
  return <div className="empty-state"><span className="empty-state__rule" /><h3>{title}</h3><p>{description}</p>{action}</div>;
}

export function StatusTag({ value }: { value: string }) {
  const normalized = value.toLowerCase();
  const state = ['active', 'completed', 'posted', 'open', 'success'].some((word) => normalized.includes(word)) ? 'success'
    : ['pending', 'review', 'processing'].some((word) => normalized.includes(word)) ? 'pending'
    : ['failed', 'frozen', 'blocked', 'declined', 'closed'].some((word) => normalized.includes(word)) ? 'danger' : 'neutral';
  return <span className={`status-tag status-tag--${state}`}><span />{value.replaceAll('_', ' ')}</span>;
}

export function TransactionRow({ transaction }: { transaction: Transaction }) {
  const inbound = transaction.direction === 'inbound' || transaction.direction === 'incoming';
  const title = transaction.memo?.trim() || transaction.kind.replaceAll('_', ' ');
  return <div className="transaction-row">
    <span className={`transaction-icon${inbound ? ' transaction-icon--in' : ''}`} aria-hidden="true">{inbound ? <ArrowDownLeft size={17} /> : <ArrowUpRight size={17} />}</span>
    <div className="transaction-copy"><strong>{title}</strong><span>{formatDateTime(transaction.createdAt)} · {transaction.reference}</span></div>
    <StatusTag value={transaction.status} />
    <strong className={`transaction-amount${inbound ? ' transaction-amount--in' : ''}`}>{inbound ? '+' : '−'}{formatMinor(transaction.amountMinor, transaction.currency)}</strong>
  </div>;
}

export function PageHeading({ eyebrow, title, description, action }: { eyebrow: string; title: string; description: string; action?: ReactNode }) {
  return <header className="page-heading"><div><div className="eyebrow">{eyebrow}</div><h1>{title}</h1><p>{description}</p></div>{action && <div className="page-heading__action">{action}</div>}</header>;
}
