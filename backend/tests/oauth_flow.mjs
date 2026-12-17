import assert from "node:assert/strict";
import { createServer } from "node:http";

const baseUrl = (process.env.AEGISBANK_BASE_URL ?? "http://127.0.0.1:3001").replace(/\/$/, "");
const mockPort = Number(process.env.AEGISBANK_MOCK_OAUTH_PORT ?? "4010");
const projectId = process.env.MANUS_PROJECT_ID ?? "aegisbank-ci-project";
const identity = {
  openId: "aegisbank-ci-oauth-user",
  name: "AegisBank CI User",
  email: "oauth-ci-user@example.test",
};

const provider = createServer(async (request, response) => {
  let body = "";
  for await (const chunk of request) body += chunk;
  const payload = body ? JSON.parse(body) : {};
  response.setHeader("content-type", "application/json");

  if (request.url === "/webdev.v1.WebDevAuthPublicService/ExchangeToken") {
    assert.equal(payload.clientId, projectId);
    assert.equal(payload.grantType, "authorization_code");
    assert.equal(payload.code, "ci-authorization-code");
    response.end(JSON.stringify({ accessToken: "ci-mock-access-token" }));
    return;
  }

  if (request.url === "/webdev.v1.WebDevAuthPublicService/GetUserInfo") {
    assert.equal(payload.accessToken, "ci-mock-access-token");
    response.end(JSON.stringify(identity));
    return;
  }

  response.statusCode = 404;
  response.end(JSON.stringify({ error: "not_found" }));
});

const listen = (server, port) =>
  new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", resolve);
  });

const close = (server) =>
  new Promise((resolve, reject) =>
    server.close((error) => (error ? reject(error) : resolve())),
  );

const cookiesFrom = (headers) => {
  assert.equal(typeof headers.getSetCookie, "function", "Node 22 Headers.getSetCookie is required");
  return headers.getSetCookie();
};

const cookiePair = (setCookie, name) => {
  const item = setCookie.find((value) => value.startsWith(name + "="));
  assert.ok(item, `Expected ${name} Set-Cookie header`);
  return item.split(";", 1)[0];
};

try {
  await listen(provider, mockPort);
  const origin = new URL(baseUrl).origin;

  const start = await fetch(`${baseUrl}/api/auth/start`, {
    method: "POST",
    headers: { origin },
    redirect: "manual",
  });
  assert.equal(start.status, 200, "OAuth start should return an authorization URL");
  const startBody = await start.json();
  const authorizationUrl = new URL(startBody.authorizationUrl);
  assert.equal(authorizationUrl.searchParams.get("appId"), projectId);
  assert.equal(
    authorizationUrl.searchParams.get("redirectUri"),
    `${origin}/api/auth/callback`,
  );
  assert.equal(authorizationUrl.searchParams.get("responseType"), "code");
  const state = authorizationUrl.searchParams.get("state");
  assert.ok(state, "OAuth state must be present");
  const oauthCookie = cookiePair(cookiesFrom(start.headers), "aegis_oauth_nonce");

  const callback = await fetch(
    `${baseUrl}/api/auth/callback?${new URLSearchParams({
      code: "ci-authorization-code",
      state,
    })}`,
    {
      headers: { cookie: oauthCookie },
      redirect: "manual",
    },
  );
  assert.equal(callback.status, 303, "valid OAuth callback should redirect");
  assert.equal(new URL(callback.headers.get("location")).origin, origin);
  const sessionCookie = cookiePair(cookiesFrom(callback.headers), "webdev_app_session");

  const me = await fetch(`${baseUrl}/api/auth/me`, {
    headers: { cookie: sessionCookie },
  });
  assert.equal(me.status, 200, "new session must authenticate");
  const meBody = await me.json();
  assert.equal(meBody.user.email, identity.email);
  assert.equal(meBody.user.role, "customer", "missing admin allowlist must fail closed");
  assert.ok(meBody.csrfToken, "authenticated session must return a CSRF token");

  const replay = await fetch(
    `${baseUrl}/api/auth/callback?${new URLSearchParams({
      code: "ci-authorization-code",
      state,
    })}`,
    {
      headers: { cookie: oauthCookie },
      redirect: "manual",
    },
  );
  assert.equal(replay.status, 401, "a consumed OAuth state must not be reusable");

  const secondStart = await fetch(`${baseUrl}/api/auth/start`, {
    method: "POST",
    headers: { origin },
  });
  assert.equal(secondStart.status, 200);
  const secondBody = await secondStart.json();
  const secondUrl = new URL(secondBody.authorizationUrl);
  const secondState = secondUrl.searchParams.get("state");
  const secondCookie = cookiePair(cookiesFrom(secondStart.headers), "aegis_oauth_nonce");
  const nonce = secondCookie.split("=", 2)[1];
  const wrongFinalCharacter = nonce.endsWith("x") ? "y" : "x";
  const wrongNonceCookie = `aegis_oauth_nonce=${nonce.slice(0, -1)}${wrongFinalCharacter}`;

  const wrongNonce = await fetch(
    `${baseUrl}/api/auth/callback?${new URLSearchParams({
      code: "ci-authorization-code",
      state: secondState,
    })}`,
    {
      headers: { cookie: wrongNonceCookie },
      redirect: "manual",
    },
  );
  assert.equal(wrongNonce.status, 401, "OAuth callback must reject a mismatched browser nonce");

  const logout = await fetch(`${baseUrl}/api/auth/logout`, {
    method: "POST",
    headers: {
      origin,
      cookie: sessionCookie,
      "x-csrf-token": meBody.csrfToken,
    },
  });
  assert.equal(logout.status, 204, "valid CSRF token should permit logout");

  const afterLogout = await fetch(`${baseUrl}/api/auth/me`, {
    headers: { cookie: sessionCookie },
  });
  assert.equal(afterLogout.status, 401, "revoked session must no longer authenticate");

  process.stdout.write("OAuth callback smoke test passed: start, exchange, identity, session, nonce, replay, CSRF logout.\n");
} finally {
  await close(provider);
}
