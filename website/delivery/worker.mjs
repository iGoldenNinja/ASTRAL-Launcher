/** Static, versioned ASTRAL downloads. This Worker has no listing or upload route. */
const releases = /* RELEASES */ {};
const preview = /* PREVIEW */ false;

function error(status, headers = {}) {
  return new Response(null, { status, headers: {
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    ...headers
  } });
}

// Accept a single HTTP byte range, including a suffix or an open end.
export function byteRange(value, size) {
  const match = /^bytes=(\d*)-(\d*)$/i.exec(value.trim());
  if (!match || (!match[1] && !match[2])) return null;
  const start = match[1] ? Number(match[1]) : Math.max(0, size - Number(match[2]));
  const end = match[1] && match[2] ? Math.min(size - 1, Number(match[2])) : size - 1;
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) ||
      start < 0 || start >= size || end < start) return null;
  return { offset: start, length: end - start + 1 };
}

export async function serve(request, env) {
  const url = new URL(request.url);
  if (!Object.hasOwn(releases, url.pathname)) return env.ASSETS.fetch(request);
  if (url.protocol !== "https:") return error(400);
  if (!["GET", "HEAD"].includes(request.method)) return error(405, {Allow: "GET, HEAD"});
  if (preview && !url.hostname.endsWith(".astral-launcher-win.pages.dev")) return error(503);
  const file = releases[url.pathname];
  if (!preview && !file.version) return error(409);
  const tag = '"sha256-' + file.sha256 + '"';
  const head = request.method === "HEAD";
  const raw = request.headers.get("Range");
  const condition = request.headers.get("If-Range");
  const partial = !head && raw !== null && (condition === null || condition === tag);
  const range = partial && byteRange(raw, file.size);
  if (partial && !range) return error(416, {"Content-Range": "bytes */" + file.size});
  let object;
  try {
    object = head ? await env.RELEASES.head(file.key) :
      await env.RELEASES.get(file.key, range ? {range} : {});
  } catch {
    return error(503, {"Retry-After": "60"});
  }
  if (!object) return error(503, {"Retry-After": "60"});
  const mismatch = object.size !== file.size ||
    (!preview && object.version !== file.version) ||
    (range && (object.range?.offset !== range.offset || object.range?.length !== range.length));
  if (mismatch) {
    if (object.body) await object.body.cancel();
    return error(409);
  }
  const headers = new Headers({
    "Accept-Ranges": "bytes",
    "Content-Disposition": 'attachment; filename="' + file.name + '"',
    "Content-Type": file.mime,
    "Content-Length": String(range ? range.length : file.size),
    "Cache-Control": preview ? "no-store" : "public, max-age=86400, immutable, no-transform",
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "no-referrer",
    "X-Astral-Source": "r2",
    "X-Astral-SHA256": file.sha256,
    "ETag": tag
  });
  if (preview) headers.set("X-Astral-Object-Version", object.version);
  if (range) headers.set("Content-Range", "bytes " + range.offset + "-" +
    (range.offset + range.length - 1) + "/" + file.size);
  return new Response(head ? null : object.body, {status: range ? 206 : 200, headers});
}

export default {fetch: serve};
