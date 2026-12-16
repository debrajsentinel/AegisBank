export class ApiError extends Error {
  readonly status: number;
  readonly code?: string;

  constructor(message: string, status: number, code?: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
  }
}

export interface User {
  id: string;
  name: string;
  email: string;
  role: 'customer' | 'admin' | string;
}

export interface AuthResponse {
  user: User;
  csrfToken: string;
}

export interface Account {
  id: string;
  accountNumber: string;
  type: string;
  status: string;
  currency: string;
  balanceMinor: number;
}

export interface Transaction {
  reference: string;
  kind: string;
  status: string;
  amountMinor: number;
  currency: string;
  memo: string | null;
  createdAt: string;
  direction: 'inbound' | 'outbound' | string;
  sourceLast4: string | null;
  destinationLast4: string | null;
}

export interface Dashboard {
  accounts: Account[];
  recentTransactions: Transaction[];
  totalBalanceMinor: number;
}

export interface SecurityData {
  events: Record<string, unknown>[];
  sessions: Record<string, unknown>[];
}

async function request<T>(path: string, options: RequestInit = {}, csrfToken?: string): Promise<T> {
  const headers = new Headers(options.headers);
  headers.set('Accept', 'application/json');
  if (options.body && !headers.has('Content-Type')) headers.set('Content-Type', 'application/json');
  if (csrfToken) headers.set('x-csrf-token', csrfToken);

  let response: Response;
  try {
    response = await fetch(path, { ...options, headers, credentials: 'include' });
  } catch {
    throw new ApiError('We could not reach AegisBank. Check your connection and try again.', 0, 'NETWORK_ERROR');
  }

  if (!response.ok) {
    let message = response.status === 401 ? 'Your session has ended. Sign in again to continue.'
      : response.status === 403 ? 'You do not have permission to view or change this information.'
      : response.status >= 500 ? 'AegisBank could not complete that request. Please try again.'
      : `Request could not be completed (${response.status}).`;
    let code: string | undefined;
    try {
      const payload = await response.json() as { error?: unknown; message?: unknown; code?: unknown };
      const nested = payload.error && typeof payload.error === 'object'
        ? payload.error as { message?: unknown; code?: unknown }
        : undefined;
      const candidate = typeof payload.error === 'string' ? payload.error : nested?.message ?? payload.message;
      if (typeof candidate === 'string' && candidate.trim()) message = candidate;
      if (typeof nested?.code === 'string') code = nested.code;
      else if (typeof payload.code === 'string') code = payload.code;
    } catch { /* Error responses may have no JSON body. */ }
    throw new ApiError(message, response.status, code);
  }

  if (response.status === 204) return undefined as T;
  const text = await response.text();
  if (!text) return undefined as T;
  try {
    return JSON.parse(text) as T;
  } catch {
    throw new ApiError('The server returned an unreadable response. Please try again.', response.status, 'INVALID_RESPONSE');
  }
}

export const api = {
  get: <T>(path: string) => request<T>(path),
  post: <T>(path: string, body?: unknown, csrfToken?: string) => request<T>(path, {
    method: 'POST',
    body: body === undefined ? undefined : JSON.stringify(body),
  }, csrfToken),
  auth: () => request<AuthResponse>('/api/auth/me'),
  startAuth: () => request<{ authorizationUrl: string }>('/api/auth/start', { method: 'POST' }),
  logout: (csrfToken: string) => request<void>('/api/auth/logout', { method: 'POST' }, csrfToken),
};
