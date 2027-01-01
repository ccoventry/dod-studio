// Reading Sentry's DSN: the one line Sentry gives a project, holding its key
// and where its reports go.

const SENTRY_HOST = /(^|\.)sentry\.io$/;
const KEY = /^[0-9a-f]{32}$/;
const PROJECT_PATH = /^\/(\d+)$/;

/**
 * The key and the report address in a DSN (`https://<key>@<host>/<project>`).
 * Null when `text` is missing or isn't a sentry.io DSN, so a mistyped secret
 * can't send reports to some other server.
 */
export function parseDsn(text) {
  const url = URL.parse((text ?? '').trim());
  if (!url || url.protocol !== 'https:') return null;
  const project = PROJECT_PATH.exec(url.pathname)?.[1];
  if (!project || !SENTRY_HOST.test(url.hostname) || !KEY.test(url.username)) return null;
  return { key: url.username, envelopeUrl: `https://${url.hostname}/api/${project}/envelope/` };
}
