/**
 * Public API facade. Feature clients own commands; shared IPC owns transport.
 *
 * Every member is an async call that lazily loads only its owning domain client
 * on first invocation (so cold boot only loads `health`/`settings`/`vault`
 * instead of all 29 feature clients). Each member keeps one stable function
 * identity, so it is safe in dependency arrays and as a query function.
 */
import {
  CLIENT_LOADERS,
  METHOD_TO_DOMAIN,
  type ApiDomain,
  type ClientMethod,
  type VaultClients,
} from './apiClients';

export type ApiClient = VaultClients;

const loadedDomains = new Map<ApiDomain, Promise<Record<string, ClientMethod>>>();

function loadDomain(domain: ApiDomain): Promise<Record<string, ClientMethod>> {
  let pending = loadedDomains.get(domain);
  if (!pending) {
    pending = Promise.resolve()
      .then(() => CLIENT_LOADERS[domain]())
      .catch((err: unknown) => {
        loadedDomains.delete(domain);
        throw err;
      });
    loadedDomains.set(domain, pending);
  }
  return pending;
}

const methods = new Map<string, ClientMethod>();

export const VaultAPI = new Proxy({} as VaultClients, {
  get(target, name) {
    // Not a thenable, and no symbol-keyed or React/JSON inspection members.
    if (
      typeof name !== 'string' ||
      name === 'then' ||
      name === '$$typeof' ||
      name === 'toJSON'
    ) {
      return undefined;
    }
    if (name in Object.prototype) {
      return Reflect.get(target, name);
    }
    let method = methods.get(name);
    if (!method) {
      method = async (...args) => {
        const domain = METHOD_TO_DOMAIN.get(name);
        if (!domain) {
          throw new Error(`Unknown VaultAPI method: "${name}"`);
        }
        const client = await loadDomain(domain);
        const fn = client[name];
        if (typeof fn !== 'function') {
          throw new Error(`VaultAPI method "${name}" is not available in domain "${domain}"`);
        }
        return fn(...args);
      };
      methods.set(name, method);
    }
    return method;
  },
  has(target, name) {
    return (typeof name === 'string' && METHOD_TO_DOMAIN.has(name)) || Reflect.has(target, name);
  },
});

export default VaultAPI;
