import { useEffect, useMemo, useRef, useState } from 'react';
import type { FormEvent, ReactNode } from 'react';
import { Activity, ArrowLeft, ArrowRight, ArrowUpRight, BadgeCheck, Banknote, Check, ChevronDown, Clock3, Download, FileSearch, Fingerprint, LayoutDashboard, LockKeyhole, LogOut, Menu, Plus, Search, ShieldAlert, ShieldCheck, UserRound, WalletCards, X } from 'lucide-react';
import { BrandMark, EmptyState, ErrorState, LoadingState, PageHeading, PortfolioNotice, StatusTag, TransactionRow } from './components';
import { api, ApiError } from './lib/api';
import type { Account, AuthResponse, Dashboard, SecurityData, Transaction, User } from './lib/api';
import { formatDateTime, formatMinor, validateTransfer } from './lib/money';
import { statementToCsv } from './lib/statement';
import type { StatementEntry } from './lib/statement';

const routeLabels: Record<string, string> = {
  '/': 'Overview', '/accounts': 'Accounts', '/transfers': 'Make a transfer', '/activity': 'Activity', '/security': 'Security', '/admin': 'Administration', '/404': 'Page not found',
};
const navItems = [
  { path: '/', label: 'Overview', icon: LayoutDashboard },
  { path: '/accounts', label: 'Accounts', icon: WalletCards },
  { path: '/transfers', label: 'Make a transfer', icon: ArrowUpRight },
  { path: '/activity', label: 'Activity', icon: Activity },
  { path: '/security', label: 'Security', icon: ShieldCheck },
];

function usePathname() {
  const [path, setPath] = useState(window.location.pathname);
  useEffect(() => {
    const onPop = () => setPath(window.location.pathname);
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, []);
  const navigate = (to: string, replace = false) => {
    if (replace) window.history.replaceState({}, '', to);
    else window.history.pushState({}, '', to);
    setPath(to);
    window.scrollTo({ top: 0, behavior: 'smooth' });
  };
  return [path, navigate] as const;
}

function useResource<T>(key: string, loader: () => Promise<T>) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<{ loading: boolean; data?: T; error?: Error }>({ loading: true });
  useEffect(() => {
    let active = true;
    setState({ loading: true });
    loader().then((data) => { if (active) setState({ loading: false, data }); })
      .catch((error: unknown) => { if (active) setState({ loading: false, error: error instanceof Error ? error : new Error('Unexpected error.') }); });
    return () => { active = false; };
    // The caller's key fully describes the resource; changing it restarts the request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt]);
  return { ...state, retry: () => setAttempt((value) => value + 1) };
}

function listFrom<T>(value: unknown, names: string[]): T[] {
  if (Array.isArray(value)) return value as T[];
  if (value && typeof value === 'object') {
    const object = value as Record<string, unknown>;
    for (const name of names) if (Array.isArray(object[name])) return object[name] as T[];
  }
  return [];
}
function getNextCursor(value: unknown): string | null {
  if (!value || typeof value !== 'object') return null;
  const record = value as Record<string, unknown>;
  const cursor = record.nextCursor ?? record.cursor;
  return typeof cursor === 'string' && cursor.length > 0 ? cursor : null;
}
function fullName(user: User) { return user.name?.trim() || user.email; }

export default function App() {
  const [path, navigate] = usePathname();
  const [auth, setAuth] = useState<AuthResponse | null>(null);
  const [authLoading, setAuthLoading] = useState(true);
  const [authError, setAuthError] = useState('');
  const [mobileNav, setMobileNav] = useState(false);
  const [signingOut, setSigningOut] = useState(false);

  const checkAuth = () => {
    setAuthLoading(true); setAuthError('');
    api.auth().then((value) => { setAuth(value); setAuthLoading(false); })
      .catch((error: unknown) => {
        setAuth(null); setAuthLoading(false);
        if (!(error instanceof ApiError && error.status === 401)) setAuthError(error instanceof Error ? error.message : 'Unable to check your session.');
      });
  };
  useEffect(() => { checkAuth(); }, []);

  const signOut = async () => {
    if (!auth) return;
    setSigningOut(true);
    try { await api.logout(auth.csrfToken); setAuth(null); navigate('/'); }
    catch (error) { setAuthError(error instanceof Error ? error.message : 'Sign out could not be completed.'); }
    finally { setSigningOut(false); }
  };

  if (authLoading) return <main className="auth-shell"><BrandMark /><LoadingState label="Checking your secure session" /><PortfolioNotice /></main>;
  if (!auth) return <LoginScreen error={authError} onRetry={authError ? checkAuth : undefined} />;

  const validPath = Object.hasOwn(routeLabels, path) ? path : '/404';
  const navTo = (next: string) => { navigate(next); setMobileNav(false); };
  return <div className="app-frame">
    <PortfolioNotice />
    <div className="app-layout">
      <aside className={`sidebar${mobileNav ? ' sidebar--open' : ''}`} aria-label="Main navigation">
        <div className="sidebar__brand"><BrandMark /><span>Aegis<span>Bank</span></span><button className="icon-button sidebar-close" aria-label="Close navigation" onClick={() => setMobileNav(false)}><X size={18} /></button></div>
        <div className="nav-caption">YOUR PORTFOLIO</div>
        <nav className="nav-list">{navItems.map(({ path: target, label, icon: Icon }) => <button key={target} className={`nav-item${validPath === target ? ' nav-item--active' : ''}`} aria-current={validPath === target ? 'page' : undefined} onClick={() => navTo(target)}><Icon size={18} strokeWidth={1.8} /><span>{label}</span>{target === '/transfers' && <span className="nav-item__plus"><Plus size={13} /></span>}</button>)}</nav>
        {auth.user.role === 'admin' && <><div className="nav-caption nav-caption--spaced">OPERATIONS</div><nav className="nav-list"><button className={`nav-item${validPath === '/admin' ? ' nav-item--active' : ''}`} aria-current={validPath === '/admin' ? 'page' : undefined} onClick={() => navTo('/admin')}><LockKeyhole size={18} strokeWidth={1.8} /><span>Administration</span></button></nav></>}
        <div className="sidebar__bottom"><div className="sidebar-note"><ShieldCheck size={15} /><span>Every transfer is checked before it posts.</span></div><button className="user-chip" onClick={signOut} disabled={signingOut} aria-label={`Sign out ${fullName(auth.user)}`}><span className="user-avatar"><UserRound size={17} /></span><span className="user-chip__copy"><strong>{fullName(auth.user)}</strong><small>{auth.user.role === 'admin' ? 'Administrator' : 'Portfolio member'}</small></span><LogOut size={15} className="user-chip__logout" /></button></div>
      </aside>
      {mobileNav && <button className="mobile-scrim" aria-label="Close navigation" onClick={() => setMobileNav(false)} />}
      <div className="workspace">
        <header className="topbar"><button className="icon-button mobile-menu" aria-label="Open navigation" aria-expanded={mobileNav} onClick={() => setMobileNav(true)}><Menu size={20} /></button><div className="breadcrumbs"><span>Portfolio</span><span>/</span><strong>{routeLabels[validPath]}</strong></div><div className="topbar__right"><span className="secure-indicator"><span /> Secure session</span><span className="topbar-divider" /><span className="topbar-initials">{fullName(auth.user).slice(0, 1).toUpperCase()}</span></div></header>
        <main className="main-content" id="main-content" tabIndex={-1}>
          {validPath === '/' && <OverviewPage user={auth.user} navigate={navTo} />}
          {validPath === '/accounts' && <AccountsPage navigate={navTo} />}
          {validPath === '/transfers' && <TransferPage csrfToken={auth.csrfToken} />}
          {validPath === '/activity' && <ActivityPage />}
          {validPath === '/security' && <SecurityPage />}
          {validPath === '/admin' && (auth.user.role === 'admin' ? <AdminPage user={auth.user} csrfToken={auth.csrfToken} /> : <ForbiddenPage />)}
          {validPath === '/404' && <NotFound onHome={() => navTo('/')} />}
        </main>
        <footer className="page-footer"><span>AEGISBANK · PORTFOLIO ENVIRONMENT</span><span>Synthetic funds only</span></footer>
      </div>
    </div>
    {authError && <div className="toast-error" role="alert"><CircleAlertIcon />{authError}<button className="icon-button" aria-label="Dismiss message" onClick={() => setAuthError('')}><X size={16} /></button></div>}
  </div>;
}

function CircleAlertIcon() { return <ShieldAlert size={17} aria-hidden="true" />; }

function LoginScreen({ error, onRetry }: { error: string; onRetry?: () => void }) {
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState('');
  const begin = async () => {
    setBusy(true); setLocalError('');
    try {
      const { authorizationUrl } = await api.startAuth();
      if (!authorizationUrl) throw new Error('Sign-in could not be started. Please try again.');
      window.location.assign(authorizationUrl);
    } catch (reason) { setLocalError(reason instanceof Error ? reason.message : 'Sign-in could not be started. Please try again.'); setBusy(false); }
  };
  return <main className="login-page"><PortfolioNotice /><section className="login-panel" aria-labelledby="login-heading"><div className="login-brand"><BrandMark /><span>Aegis<span>Bank</span></span></div><div className="login-grid"><div className="login-copy"><div className="eyebrow">PORTFOLIO LEDGER · SANDBOX</div><h1 id="login-heading">Your balances,<br />accounted for.</h1><p>Check account activity and prepare internal transfers. Every balance here is synthetic.</p><div className="login-proof"><span><BadgeCheck size={17} /> Session protected</span><span><Fingerprint size={17} /> Secure platform sign-in</span></div></div><div className="login-card"><div className="login-card__icon"><ShieldCheck size={22} /></div><h2>Sign in securely</h2><p>Continue with your authenticated AegisBank portfolio account.</p>{(error || localError) && <div className="inline-alert" role="alert"><CircleAlertIcon />{localError || error}</div>}<button className="button button--primary button--wide" onClick={begin} disabled={busy}>{busy ? <><span className="button-spinner" /> Connecting securely…</> : <>Continue to sign in <ArrowRight size={17} /></>}</button>{onRetry && <button className="text-button login-retry" onClick={onRetry}>Check session again</button>}<div className="login-card__foot"><LockKeyhole size={13} /> Your session is verified by the platform.</div></div></div><div className="login-footnote"><span>PRECISE BY DESIGN</span><span>Portfolio funds only · no external bank connection</span></div></section></main>;
}

function OverviewPage({ user, navigate }: { user: User; navigate: (path: string) => void }) {
  const dashboard = useResource<Dashboard>('dashboard', () => api.get<Dashboard>('/api/dashboard'));
  const security = useResource<SecurityData>('overview-security', () => api.get<SecurityData>('/api/security'));
  return <>
    <PageHeading eyebrow="YOUR PORTFOLIO · OVERVIEW" title={`Good to see you${user.name?.trim() ? `, ${user.name.trim().split(/\s+/)[0]}` : ''}.`} description="A current view of your synthetic portfolio and account activity." action={<button className="button button--primary" onClick={() => navigate('/transfers')}><ArrowUpRight size={16} /> Make a transfer</button>} />
    {dashboard.loading ? <LoadingState label="Loading portfolio overview" /> : dashboard.error ? <ErrorState message={dashboard.error.message} onRetry={dashboard.retry} /> : dashboard.data && <>
      <section className="balance-banner" aria-label="Portfolio balance"><div className="balance-banner__top"><span className="eyebrow">TOTAL PORTFOLIO BALANCE</span><span className="pill-secure"><span /> LEDGER BALANCE</span></div><div className="balance-value">{formatMinor(dashboard.data.totalBalanceMinor, 'USD')}</div><p>Across {dashboard.data.accounts.length} {dashboard.data.accounts.length === 1 ? 'account' : 'accounts'} · Synthetic USD</p><div className="balance-banner__mark" aria-hidden="true"><BrandMark /></div></section>
      <div className="overview-grid"><section className="section-block"><div className="section-head"><div><div className="eyebrow">ACCOUNTS</div><h2>Your accounts</h2></div><button className="subtle-link" onClick={() => navigate('/accounts')}>View all <ArrowRight size={14} /></button></div>
        {dashboard.data.accounts.length ? <div className="account-list">{dashboard.data.accounts.slice(0, 3).map((account) => <AccountRow key={account.id} account={account} />)}</div> : <EmptyInline title="No accounts yet" text="Accounts will appear here when available." action={<button className="subtle-link" onClick={() => navigate('/accounts')}>Open accounts <ArrowRight size={14} /></button>} />}</section>
        <aside className="context-panel"><div className="context-panel__head"><span className="context-icon"><ShieldCheck size={18} /></span><div><div className="eyebrow">SECURITY</div><h2>Your access</h2></div></div>{security.loading ? <div className="context-status"><span className="mini-spinner" /> Checking security status…</div> : security.error ? <div className="context-status context-status--error"><span>{security.error.message}</span><button className="text-button" onClick={security.retry}>Retry</button></div> : <><div className="security-status"><span className="security-status__dot" /><div><strong>Session active</strong><span>Authenticated portfolio access</span></div></div><div className="context-divider" /><div className="context-metric"><span>Recent security events</span><strong>{security.data?.events.length ?? 0}</strong></div><button className="context-link" onClick={() => navigate('/security')}>Review security center <ArrowRight size={14} /></button></>}</aside>
      </div>
      <section className="section-block activity-section"><div className="section-head"><div><div className="eyebrow">LEDGER · LATEST</div><h2>Recent activity</h2></div><button className="subtle-link" onClick={() => navigate('/activity')}>Full activity <ArrowRight size={14} /></button></div>{dashboard.data.recentTransactions.length ? <div className="transaction-list">{dashboard.data.recentTransactions.slice(0, 5).map((transaction) => <TransactionRow key={`${transaction.reference}-${transaction.createdAt}`} transaction={transaction} />)}</div> : <EmptyInline title="Nothing to report yet" text="Posted activity will appear here once it's recorded in your ledger." />}</section>
    </>}
    <div className="assurance-note"><ShieldCheck size={16} /><p>Portfolio funds only. Balances represent synthetic USD and cannot be withdrawn or sent to external banks.</p></div>
  </>;
}

function AccountRow({ account }: { account: Account }) {
  return <div className="account-row"><span className="account-symbol"><Banknote size={18} /></span><div className="account-row__copy"><strong>{account.type.replaceAll('_', ' ')}</strong><span>•••• {account.accountNumber.slice(-4)} · {account.currency}</span></div><StatusTag value={account.status} /><strong className="account-amount">{formatMinor(account.balanceMinor, account.currency)}</strong></div>;
}

function AccountStatementDownload({ account }: { account: Account }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const download = async () => {
    setBusy(true);
    setError('');
    try {
      const entries: StatementEntry[] = [];
      let cursor: string | null = null;
      let accountNumber = account.accountNumber;
      let pages = 0;
      do {
        const query = new URLSearchParams({ limit: '100' });
        if (cursor) query.set('cursor', cursor);
        const result = await api.get<{ account: { accountNumber: string }; transactions: StatementEntry[]; nextCursor: string | null }>(
          `/api/accounts/${encodeURIComponent(account.id)}/statement?${query.toString()}`,
        );
        if (!Array.isArray(result.transactions)) throw new Error('The statement response was incomplete.');
        accountNumber = result.account?.accountNumber || accountNumber;
        entries.push(...result.transactions);
        cursor = result.nextCursor || null;
        pages += 1;
        if (entries.length > 10_000 || pages > 100) throw new Error('This statement is too large to export in one file.');
      } while (cursor);

      const blob = new Blob([statementToCsv(entries)], { type: 'text/csv;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `aegisbank-account-${accountNumber.slice(-4)}-statement-${new Date().toISOString().slice(0, 10)}.csv`;
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : 'The statement could not be downloaded.');
    } finally {
      setBusy(false);
    }
  };
  return <div className="statement-download-wrap"><button className="button button--secondary statement-download" onClick={download} disabled={busy}>
    {busy ? <span className="button-spinner button-spinner--dark" /> : <Download size={14} />}{busy ? 'Preparing…' : 'Download statement'}
  </button>{error && <span className="statement-download-error" role="alert">{error}</span>}</div>;
}

function AccountsPage({ navigate }: { navigate: (path: string) => void }) {
  const resource = useResource<unknown>('accounts', () => api.get<unknown>('/api/accounts'));
  const accounts = useMemo(() => listFrom<Account>(resource.data, ['accounts']), [resource.data]);
  return <><PageHeading eyebrow="PORTFOLIO · ACCOUNTS" title="Accounts" description="Review account balances and status from your portfolio ledger." action={<button className="button button--primary" onClick={() => navigate('/transfers')}><ArrowUpRight size={16} /> Make a transfer</button>} />
    {resource.loading ? <LoadingState label="Loading accounts" /> : resource.error ? <ErrorState message={resource.error.message} onRetry={resource.retry} /> : accounts.length ? <><div className="account-summary-strip"><span>ACCOUNTS ON FILE</span><strong>{accounts.length}</strong><span className="strip-separator" /><span>ALL AMOUNTS</span><strong>SYNTHETIC USD</strong></div><div className="account-table">{accounts.map((account) => <article className="account-detail" key={account.id}><div className="account-detail__top"><div className="account-detail__identity"><span className="account-symbol account-symbol--large"><Banknote size={20} /></span><div><div className="eyebrow">{account.type.replaceAll('_', ' ')}</div><h2>Account ending {account.accountNumber.slice(-4)}</h2></div></div><div className="account-detail__actions"><StatusTag value={account.status} /><AccountStatementDownload account={account} /></div></div><div className="account-detail__body"><div><span>ACCOUNT NUMBER</span><strong className="mono">•••• {account.accountNumber.slice(-4)}</strong></div><div><span>AVAILABLE BALANCE</span><strong className="account-detail__balance">{formatMinor(account.balanceMinor, account.currency)}</strong></div><div><span>CURRENCY</span><strong>{account.currency}</strong></div></div></article>)}</div><p className="disclosure-line"><ShieldCheck size={15} /> Synthetic portfolio funds · no external bank connection</p></> : <EmptyState title="No accounts available" description="There are no portfolio accounts to show for this session." />}
  </>;
}

function TransferPage({ csrfToken }: { csrfToken: string }) {
  const accountsResource = useResource<unknown>('transfer-accounts', () => api.get<unknown>('/api/accounts'));
  const accounts = useMemo(() => listFrom<Account>(accountsResource.data, ['accounts']), [accountsResource.data]);
  const eligibleAccounts = accounts.filter((account) => account.status.toLowerCase() === 'active');
  const [form, setForm] = useState({ sourceAccountId: '', recipientAccountNumber: '', amount: '', memo: '' });
  const [step, setStep] = useState<'form' | 'review' | 'receipt'>('form');
  const [attemptKey, setAttemptKey] = useState('');
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [serverError, setServerError] = useState('');
  const [busy, setBusy] = useState(false);
  const [receipt, setReceipt] = useState<Record<string, unknown> | null>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const source = eligibleAccounts.find((account) => account.id === form.sourceAccountId);
  const validation = validateTransfer(form, source?.balanceMinor);
  const edit = (key: keyof typeof form, value: string) => {
    setForm((current) => ({ ...current, [key]: value }));
    setFieldErrors((current) => ({ ...current, [key]: '' })); setServerError('');
  };
  const review = (event: FormEvent) => {
    event.preventDefault();
    const result = validateTransfer(form, source?.balanceMinor);
    setFieldErrors(result.errors);
    if (!result.valid) { formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus(); return; }
    const key = typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
    setAttemptKey(key); setStep('review'); setServerError('');
  };
  const submitTransfer = async () => {
    const checked = validateTransfer(form, source?.balanceMinor);
    if (!checked.valid || !source || !attemptKey) { setStep('form'); setServerError('Please review the transfer details before continuing.'); return; }
    setBusy(true); setServerError('');
    try {
      const result = await api.post<Record<string, unknown>>('/api/transfers', {
        sourceAccountId: form.sourceAccountId,
        recipientAccountNumber: form.recipientAccountNumber.trim(),
        amountMinor: checked.amountMinor,
        memo: form.memo.trim(),
        idempotencyKey: attemptKey,
      }, csrfToken);
      const transfer = result?.transfer;
      setReceipt(transfer && typeof transfer === 'object' ? transfer as Record<string, unknown> : result || {}); setStep('receipt');
    } catch (error) { setServerError(error instanceof Error ? error.message : 'Transfer could not be completed.'); }
    finally { setBusy(false); }
  };
  const reset = () => { setStep('form'); setReceipt(null); setAttemptKey(''); setFieldErrors({}); setServerError(''); setForm({ sourceAccountId: '', recipientAccountNumber: '', amount: '', memo: '' }); };

  return <><PageHeading eyebrow="PORTFOLIO · INTERNAL LEDGER" title="Make a transfer" description="Move synthetic funds between eligible portfolio accounts. Every transfer is checked before it posts." />
    <div className="transfer-layout"><div className="transfer-main">
      {accountsResource.loading ? <LoadingState label="Checking eligible accounts" /> : accountsResource.error ? <ErrorState message={accountsResource.error.message} onRetry={accountsResource.retry} /> : eligibleAccounts.length === 0 ? <EmptyState title="No active source accounts" description="An active portfolio account is required before you can prepare a transfer." /> : step === 'receipt' ? <ReceiptPanel receipt={receipt} amountMinor={validation.amountMinor} source={source} onNew={reset} /> : step === 'review' ? <section className="transfer-card" aria-labelledby="review-heading"><div className="step-label"><span>STEP 2 OF 2</span><span>TRANSFER REVIEW</span></div><h2 id="review-heading">Check every detail.</h2><p className="transfer-intro">Confirm the portfolio movement below. It will only post after the server verifies the account and balance.</p><div className="review-ledger"><ReviewLine label="FROM ACCOUNT" value={`${source?.type ?? 'Account'} · ending ${source?.accountNumber.slice(-4) ?? '—'}`} /><ReviewLine label="TO ACCOUNT" value={`Account ending ${form.recipientAccountNumber.slice(-4)}`} /><ReviewLine label="TRANSFER AMOUNT" value={formatMinor(validation.amountMinor ?? 0, source?.currency ?? 'USD')} emphasized /><ReviewLine label="FEE" value={formatMinor(0, source?.currency ?? 'USD')} /><ReviewLine label="REMAINING BALANCE" value={formatMinor((source?.balanceMinor ?? 0) - (validation.amountMinor ?? 0), source?.currency ?? 'USD')} /><ReviewLine label="MEMO" value={form.memo.trim() || 'No memo'} /></div><div className="review-disclosure"><ShieldCheck size={17} /><span>Internal portfolio transfer only. No external bank or payment network is involved.</span></div>{serverError && <div className="inline-alert" role="alert"><CircleAlertIcon />{serverError}</div>}<div className="form-actions"><button className="button button--secondary" onClick={() => { setStep('form'); setServerError(''); }}> <ArrowLeft size={16} /> Edit details</button><button className="button button--primary" onClick={submitTransfer} disabled={busy}>{busy ? <><span className="button-spinner" /> Checking…</> : <>Confirm transfer <ArrowRight size={16} /></>}</button></div></section> : <form className="transfer-card" ref={formRef} onSubmit={review} noValidate><div className="step-label"><span>STEP 1 OF 2</span><span>TRANSFER DETAILS</span></div><h2>Where should it go?</h2><p className="transfer-intro">Choose a source account and enter the portfolio account number and amount.</p>{serverError && <div className="inline-alert" role="alert"><CircleAlertIcon />{serverError}</div>}
        <label className="field-label" htmlFor="source-account">Transfer from</label><div className="select-wrap"><select id="source-account" value={form.sourceAccountId} onChange={(event) => edit('sourceAccountId', event.target.value)} aria-invalid={Boolean(fieldErrors.sourceAccountId)} aria-describedby={fieldErrors.sourceAccountId ? 'source-error' : undefined}><option value="">Choose a portfolio account</option>{eligibleAccounts.map((account) => <option key={account.id} value={account.id}>{account.type.replaceAll('_', ' ')} · ending {account.accountNumber.slice(-4)} · {formatMinor(account.balanceMinor, account.currency)}</option>)}</select><ChevronDown size={16} aria-hidden="true" /></div>{fieldErrors.sourceAccountId && <FieldError id="source-error" text={fieldErrors.sourceAccountId} />}{source && <div className="available-note">Available balance <strong>{formatMinor(source.balanceMinor, source.currency)}</strong></div>}
        <label className="field-label" htmlFor="recipient-number">Recipient account number</label><input id="recipient-number" className="text-input mono" type="text" inputMode="text" autoComplete="off" autoCapitalize="characters" maxLength={32} placeholder="Enter portfolio account number" value={form.recipientAccountNumber} onChange={(event) => edit('recipientAccountNumber', event.target.value.replace(/\s/g, ''))} aria-invalid={Boolean(fieldErrors.recipientAccountNumber)} aria-describedby={fieldErrors.recipientAccountNumber ? 'recipient-error' : 'recipient-hint'} /><div className="field-hint" id={fieldErrors.recipientAccountNumber ? 'recipient-error' : 'recipient-hint'}>{fieldErrors.recipientAccountNumber || 'Portfolio accounts only. External bank accounts are not supported.'}</div>
        <label className="field-label" htmlFor="transfer-amount">Amount <span className="field-currency">{source?.currency ?? 'USD'}</span></label><div className="amount-input-wrap"><span aria-hidden="true">$</span><input id="transfer-amount" className="text-input amount-input" type="text" inputMode="decimal" autoComplete="off" placeholder="0.00" value={form.amount} onChange={(event) => edit('amount', event.target.value)} aria-invalid={Boolean(fieldErrors.amount)} aria-describedby={fieldErrors.amount ? 'amount-error' : undefined} /></div>{fieldErrors.amount && <FieldError id="amount-error" text={fieldErrors.amount} />}
        <label className="field-label" htmlFor="transfer-memo">Memo <span className="field-optional">OPTIONAL</span></label><input id="transfer-memo" className="text-input" type="text" maxLength={240} placeholder="What is this transfer for?" value={form.memo} onChange={(event) => edit('memo', event.target.value)} aria-invalid={Boolean(fieldErrors.memo)} aria-describedby={fieldErrors.memo ? 'memo-error' : undefined} />{fieldErrors.memo && <FieldError id="memo-error" text={fieldErrors.memo} />}
        <div className="form-actions form-actions--right"><button type="submit" className="button button--primary">Review transfer <ArrowRight size={16} /></button></div></form>}
    </div><aside className="transfer-aside"><div className="aside-heading"><span className="context-icon"><ShieldCheck size={18} /></span><div><div className="eyebrow">BEFORE YOU SEND</div><h2>Checked at every step.</h2></div></div><ul className="check-list"><li><span><Check size={13} /></span>Account ownership and status</li><li><span><Check size={13} /></span>Available synthetic balance</li><li><span><Check size={13} /></span>Duplicate submission protection</li></ul><div className="aside-disclosure"><Clock3 size={15} /><p>Transfers are reviewed by the server before a receipt is issued. A receipt appears only after successful confirmation.</p></div></aside></div>
  </>;
}

function FieldError({ id, text }: { id: string; text: string }) { return <div id={id} className="field-error" role="alert">{text}</div>; }
function ReviewLine({ label, value, emphasized }: { label: string; value: string; emphasized?: boolean }) { return <div className={`review-line${emphasized ? ' review-line--emphasis' : ''}`}><span>{label}</span><strong>{value}</strong></div>; }
function ReceiptPanel({ receipt, amountMinor, source, onNew }: { receipt: Record<string, unknown> | null; amountMinor?: number; source?: Account; onNew: () => void }) {
  const ref = receipt && (receipt.reference ?? receipt.transferReference ?? receipt.id);
  const confirmedAmount = typeof receipt?.amountMinor === 'number' ? receipt.amountMinor : amountMinor ?? 0;
  const currency = typeof receipt?.currency === 'string' ? receipt.currency : source?.currency ?? 'USD';
  return <section className="receipt-panel" aria-live="polite"><div className="receipt-success"><span><Check size={26} /></span></div><div className="eyebrow">TRANSFER CONFIRMED</div><h2>Your transfer was received.</h2><p>The server confirmed this portfolio transfer. Keep the reference below for your records.</p><div className="receipt-amount">{formatMinor(confirmedAmount, currency)}</div><div className="receipt-details"><ReviewLine label="STATUS" value={String(receipt?.status ?? 'Confirmed')} /><ReviewLine label="REFERENCE" value={ref ? String(ref) : 'Recorded by the ledger'} /><ReviewLine label="CONFIRMATION" value="Server confirmed" /><ReviewLine label="ENVIRONMENT" value="Synthetic portfolio" /></div><button className="button button--primary button--wide" onClick={onNew}>Prepare another transfer <ArrowRight size={16} /></button></section>;
}

function ActivityPage() {
  const [cursor, setCursor] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [kind, setKind] = useState('all');
  const [page, setPage] = useState(0);
  const [cursorStack, setCursorStack] = useState<(string | null)[]>([null]);
  const resource = useResource<unknown>(`activity-${cursor ?? 'first'}`, () => api.get<unknown>(`/api/activity?limit=50${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`));
  const transactions = useMemo(() => listFrom<Transaction>(resource.data, ['transactions', 'activity', 'items', 'events']), [resource.data]);
  const next = getNextCursor(resource.data);
  const kinds = useMemo(() => Array.from(new Set(transactions.map((item) => item.kind).filter(Boolean))), [transactions]);
  const filtered = transactions.filter((item) => {
    const searchable = `${item.reference} ${item.kind} ${item.memo ?? ''} ${item.status} ${item.sourceLast4 ?? ''} ${item.destinationLast4 ?? ''}`.toLowerCase();
    return (!query || searchable.includes(query.toLowerCase())) && (kind === 'all' || item.kind === kind);
  });
  const forward = () => { if (next) { setCursorStack((stack) => [...stack, next]); setCursor(next); setPage((n) => n + 1); } };
  const backward = () => { if (page > 0) { const stack = cursorStack.slice(0, -1); setCursorStack(stack); setCursor(stack[stack.length - 1] ?? null); setPage((n) => n - 1); } };
  return <><PageHeading eyebrow="PORTFOLIO · LEDGER" title="Activity" description="Search and review records returned by your portfolio ledger." />
    <div className="filter-bar"><label className="search-field"><Search size={17} /><span className="sr-only">Search activity</span><input type="search" placeholder="Search memo or reference" value={query} onChange={(event) => setQuery(event.target.value)} /></label><label className="filter-select-label"><span className="sr-only">Filter by activity type</span><select value={kind} onChange={(event) => setKind(event.target.value)}><option value="all">All activity types</option>{kinds.map((item) => <option key={item} value={item}>{item.replaceAll('_', ' ')}</option>)}</select><ChevronDown size={15} /></label></div>
    {resource.loading ? <LoadingState label="Loading ledger activity" /> : resource.error ? <ErrorState message={resource.error.message} onRetry={resource.retry} /> : <><div className="activity-meta"><span>{filtered.length} {filtered.length === 1 ? 'record' : 'records'} on this page</span><span>Sorted by newest available</span></div>{filtered.length ? <div className="transaction-list transaction-list--large">{filtered.map((item) => <TransactionRow key={`${item.reference}-${item.createdAt}`} transaction={item} />)}</div> : <EmptyState title={query || kind !== 'all' ? 'No matching activity' : 'No activity yet'} description={query || kind !== 'all' ? 'Try another search or clear the activity type filter.' : 'Ledger activity will appear here when recorded.'} action={(query || kind !== 'all') ? <button className="text-button" onClick={() => { setQuery(''); setKind('all'); }}>Clear filters</button> : undefined} />}<div className="pagination"><button className="button button--secondary" onClick={backward} disabled={page === 0}><ArrowLeft size={15} /> Previous</button><span>Page {page + 1}</span><button className="button button--secondary" onClick={forward} disabled={!next}>Next <ArrowRight size={15} /></button></div></>}
  </>;
}

function SecurityPage() {
  const resource = useResource<SecurityData>('security-center', () => api.get<SecurityData>('/api/security'));
  return <><PageHeading eyebrow="YOUR ACCESS · SECURITY" title="Security center" description="A transparent view of recent security events and active sessions." />
    {resource.loading ? <LoadingState label="Loading security information" /> : resource.error ? <ErrorState message={resource.error.message} onRetry={resource.retry} /> : resource.data && <div className="security-grid"><section className="data-panel"><div className="section-head"><div><div className="eyebrow">ACCOUNT ACCESS</div><h2>Recent security events</h2></div><span className="panel-count">{resource.data.events.length}</span></div>{resource.data.events.length ? <div className="security-list">{resource.data.events.map((event, index) => <SecurityRecord key={String(event.id ?? event.createdAt ?? index)} item={event} index={index} type="event" />)}</div> : <EmptyState title="No recent events" description="Security events will be listed here as they are recorded." />}</section><section className="data-panel"><div className="section-head"><div><div className="eyebrow">SESSIONS</div><h2>Active sessions</h2></div><span className="panel-count">{resource.data.sessions.length}</span></div>{resource.data.sessions.length ? <div className="security-list">{resource.data.sessions.map((session, index) => <SecurityRecord key={String(session.id ?? session.createdAt ?? index)} item={session} index={index} type="session" />)}</div> : <EmptyState title="No active sessions listed" description="There are no active sessions to display." />}</section><div className="security-callout"><ShieldCheck size={18} /><p><strong>Access is authenticated by the platform.</strong><br />Session and security records shown here are provided by AegisBank.</p></div></div>}
  </>;
}
function SecurityRecord({ item, index, type }: { item: Record<string, unknown>; index: number; type: 'event' | 'session' }) {
  const title = firstString(item, type === 'event' ? ['eventType', 'kind', 'type', 'action', 'name'] : ['device', 'userAgent', 'name', 'type']) || (type === 'event' ? `Security event ${index + 1}` : `Active session ${index + 1}`);
  const date = firstString(item, ['createdAt', 'lastSeenAt', 'startedAt', 'timestamp', 'updatedAt']);
  const sub = firstString(item, type === 'event' ? ['description', 'ipRegion', 'location', 'status'] : ['ipRegion', 'location', 'status', 'ipAddress']);
  return <article className="security-record"><span className="security-record__icon">{type === 'event' ? <Fingerprint size={17} /> : <LockKeyhole size={17} />}</span><div className="security-record__copy"><strong>{title.replaceAll('_', ' ')}</strong><span>{sub || (type === 'event' ? 'Security activity recorded' : 'Authenticated session')}</span></div><time>{date ? formatDateTime(date) : 'Time not provided'}</time></article>;
}
function firstString(item: Record<string, unknown>, keys: string[]) { for (const key of keys) if (typeof item[key] === 'string' && item[key]) return item[key] as string; return ''; }

function AdminPage({ user, csrfToken }: { user: User; csrfToken: string }) {
  const [tab, setTab] = useState<'overview' | 'accounts' | 'audit'>('overview');
  const [reload, setReload] = useState(0);
  const [actionMessage, setActionMessage] = useState('');
  const [busyId, setBusyId] = useState('');
  const endpoint = tab === 'overview' ? '/api/admin/overview' : tab === 'accounts' ? '/api/admin/accounts' : '/api/admin/audit';
  const resource = useResource<unknown>(`${endpoint}-${reload}`, () => api.get<unknown>(endpoint));
  if (user.role !== 'admin') return <ForbiddenPage />;
  const records = listFrom<Record<string, unknown>>(resource.data, ['accounts', 'events', 'audit', 'entries', 'items']);
  const doAccountAction = async (record: Record<string, unknown>, action: 'freeze' | 'unfreeze') => {
    const id = typeof record.id === 'string' ? record.id : '';
    if (!id) { setActionMessage('This account record does not include an account identifier.'); return; }
    setBusyId(id); setActionMessage('');
    try {
      await api.post(`/api/admin/accounts/${encodeURIComponent(id)}/${action}`, undefined, csrfToken);
      setActionMessage(`Account ${action === 'freeze' ? 'frozen' : 'unfrozen'} successfully.`); setReload((value) => value + 1);
    } catch (error) { setActionMessage(error instanceof Error ? error.message : 'Account action could not be completed.'); }
    finally { setBusyId(''); }
  };
  return <><PageHeading eyebrow="OPERATIONS · ADMINISTRATION" title="Administration" description="Restricted account operations and append-only portfolio audit records." />
    <div className="admin-tabs" role="tablist" aria-label="Administration sections">{(['overview', 'accounts', 'audit'] as const).map((item) => <button role="tab" aria-selected={tab === item} className={tab === item ? 'admin-tab admin-tab--active' : 'admin-tab'} key={item} onClick={() => { setTab(item); setActionMessage(''); }}>{item === 'overview' ? <LayoutDashboard size={16} /> : item === 'accounts' ? <WalletCards size={16} /> : <FileSearch size={16} />}{item === 'overview' ? 'Overview' : item === 'accounts' ? 'Accounts' : 'Audit log'}</button>)}</div>
    {actionMessage && <div className={actionMessage.toLowerCase().includes('success') ? 'inline-success' : 'inline-alert'} role="status">{actionMessage}</div>}
    {resource.loading ? <LoadingState label={`Loading admin ${tab}`} /> : resource.error ? resource.error instanceof ApiError && resource.error.status === 403 ? <ForbiddenPage /> : <ErrorState message={resource.error.message} onRetry={resource.retry} /> : tab === 'overview' ? <AdminOverview data={resource.data} /> : records.length ? tab === 'accounts' ? <div className="admin-record-list">{records.map((record, index) => <AdminAccountRecord key={String(record.id ?? index)} record={record} busy={busyId === record.id} onAction={doAccountAction} />)}</div> : <GenericRecords records={records} emptyTitle="No audit records" /> : <EmptyState title={tab === 'accounts' ? 'No managed accounts' : 'No audit records'} description={tab === 'accounts' ? 'There are no account records to review.' : 'Audit records will appear as operations are recorded.'} />}
  </>;
}
function AdminOverview({ data }: { data: unknown }) {
  if (!data || typeof data !== 'object') return <EmptyState title="No overview available" description="The administration endpoint returned no overview data." />;
  const record = data as Record<string, unknown>;
  const nested = record.overview && typeof record.overview === 'object' ? record.overview as Record<string, unknown> : record;
  const cards = Object.entries(nested).filter(([, value]) => ['string', 'number', 'boolean'].includes(typeof value)).slice(0, 8);
  return cards.length ? <div className="admin-metrics">{cards.map(([key, value]) => <article className="admin-metric" key={key}><span>{key.replace(/([A-Z])/g, ' $1').replaceAll('_', ' ').toUpperCase()}</span><strong>{typeof value === 'number' ? value.toLocaleString() : String(value)}</strong></article>)}</div> : <EmptyState title="No overview metrics" description="The administration endpoint did not provide displayable overview metrics." />;
}
function AdminAccountRecord({ record, busy, onAction }: { record: Record<string, unknown>; busy: boolean; onAction: (record: Record<string, unknown>, action: 'freeze' | 'unfreeze') => void }) {
  const status = String(record.status ?? 'unknown');
  const isFrozen = status.toLowerCase() === 'frozen';
  const type = firstString(record, ['type', 'accountType']) || 'Portfolio account';
  const number = firstString(record, ['accountNumber', 'number']);
  return <article className="admin-account"><div className="admin-account__info"><span className="account-symbol"><Banknote size={18} /></span><div><strong>{type.replaceAll('_', ' ')}{number ? ` ···· ${number.slice(-4)}` : ''}</strong><span>{firstString(record, ['ownerName', 'name', 'email']) || 'Account record'} · {firstString(record, ['currency']) || '—'}</span></div></div><StatusTag value={status} /><button className={isFrozen ? 'button button--secondary' : 'button button--danger'} disabled={busy} onClick={() => onAction(record, isFrozen ? 'unfreeze' : 'freeze')}>{busy ? 'Updating…' : isFrozen ? 'Unfreeze' : 'Freeze'}</button></article>;
}
function GenericRecords({ records, emptyTitle }: { records: Record<string, unknown>[]; emptyTitle: string }) {
  if (!records.length) return <EmptyState title={emptyTitle} description="There are no records to show." />;
  return <div className="generic-record-list">{records.map((record, index) => <article className="generic-record" key={String(record.id ?? record.reference ?? index)}>{Object.entries(record).filter(([, value]) => ['string', 'number', 'boolean'].includes(typeof value)).slice(0, 5).map(([key, value]) => <div key={key}><span>{key.replace(/([A-Z])/g, ' $1').replaceAll('_', ' ')}</span><strong>{String(value)}</strong></div>)}</article>)}</div>;
}
function ForbiddenPage() { return <section className="forbidden-panel"><span className="forbidden-icon"><LockKeyhole size={23} /></span><div className="eyebrow">RESTRICTED AREA</div><h1>Access not permitted.</h1><p>Your account does not have permission to view this administration resource. Access is enforced by the server.</p><a className="button button--secondary" href="/">Return to overview <ArrowLeft size={15} /></a></section>; }
function NotFound({ onHome }: { onHome: () => void }) { return <section className="not-found"><div className="eyebrow">404 · ROUTE NOT FOUND</div><h1>This page isn’t in your portfolio.</h1><p>The route may have moved, or the address may be incorrect.</p><button className="button button--primary" onClick={onHome}>Return to overview <ArrowRight size={16} /></button></section>; }
function EmptyInline({ title, text, action }: { title: string; text: string; action?: ReactNode }) { return <div className="empty-inline"><span className="empty-inline__dot" /><div><strong>{title}</strong><p>{text}</p>{action}</div></div>; }
