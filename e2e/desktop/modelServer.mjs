/**
 * A stand-in for a llama.cpp server, so a chat goes through the whole app and
 * its answer is known beforehand. It answers as `write` says: with text, or,
 * when `write` gives `forever`, with words that only end when the app hangs up.
 */
import http from 'node:http';

const MODEL = 'stand-in-chat';

async function bodyOf(request) {
  const parts = [];
  for await (const part of request) parts.push(part);
  return Buffer.concat(parts).toString('utf8');
}

const textOf = content => (typeof content === 'string' ? content
  : Array.isArray(content) ? content.map(part => part.text ?? '').join('\n') : '');

function json(response, status, value) {
  response.writeHead(status, { 'content-type': 'application/json' });
  response.end(JSON.stringify(value));
}

/** Starts the server. `write(prompt)` gets the whole prompt as one text. */
export async function startModelServer(write) {
  const asked = [];
  const server = http.createServer((request, response) => {
    void answer(request, response).catch(error => {
      if (!response.headersSent) json(response, 500, { error: { message: String(error) } });
      else response.destroy();
    });
  });

  async function answer(request, response) {
    const { pathname } = new URL(request.url, 'http://127.0.0.1');
    if (pathname === '/health') return json(response, 200, { status: 'ok' });
    if (pathname === '/props') {
      return json(response, 200, { total_slots: 1, default_generation_settings: { n_ctx: 32_768 } });
    }
    if (pathname === '/v1/models') {
      return json(response, 200, { object: 'list', data: [{ id: MODEL, object: 'model' }] });
    }
    if (pathname !== '/v1/chat/completions') {
      return json(response, 404, { error: { message: `The stand-in has no ${pathname}` } });
    }
    const wanted = JSON.parse(await bodyOf(request));
    // Work around the answer, such as what to remember of it. The app carries
    // on when a server turns such a request down.
    if (wanted.response_format) {
      return json(response, 400, { error: { message: 'The stand-in has no answer of this form' } });
    }
    const prompt = wanted.messages.map(message => textOf(message.content)).join('\n\n');
    const entry = { prompt, hungUp: false };
    asked.push(entry);
    const reply = write(prompt);
    if (!wanted.stream) {
      return json(response, 200, {
        id: 'stand-in', object: 'chat.completion', model: MODEL,
        choices: [{ index: 0, message: { role: 'assistant', content: reply.text ?? '' }, finish_reason: 'stop' }],
      });
    }
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    const send = (delta, finish_reason = null) => response.write(`data: ${JSON.stringify({
      id: 'stand-in', object: 'chat.completion.chunk', model: MODEL, choices: [{ index: 0, delta, finish_reason }],
    })}\n\n`);
    if (reply.forever) {
      const timer = setInterval(() => send({ content: reply.forever }), 50);
      response.on('close', () => {
        clearInterval(timer);
        entry.hungUp = true;
      });
      return undefined;
    }
    for (const word of reply.text.split(/(?<= )/)) send({ content: word });
    send({}, 'stop');
    response.end('data: [DONE]\n\n');
    return undefined;
  }

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  return {
    url: `http://127.0.0.1:${server.address().port}`,
    model: MODEL,
    asked,
    close: () => new Promise(resolve => {
      server.close(resolve);
      server.closeAllConnections();
    }),
  };
}
