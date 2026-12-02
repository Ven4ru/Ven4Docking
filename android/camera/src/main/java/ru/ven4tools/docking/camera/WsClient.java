package ru.ven4tools.docking.camera;

import java.io.BufferedInputStream;
import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.locks.ReentrantLock;

/**
 * Minimal WebSocket client (ws:// only, no extensions): the handshake with a Bearer token,
 * masked text / binary / ping / pong / close frames, a reader thread for the agent's orders.
 * The agent lives on the LAN without TLS, like the rest of Ven4Docking.
 */
final class WsClient implements Closeable {
    /** Agent orders are small; a big frame from the PC is an error. */
    private static final int MAX_INBOUND = 64 * 1024;

    interface Listener {
        void onText(String text);

        /** The connection ended (closed by the PC, broken, or closed here). */
        void onClosed(String why);
    }

    /** The agent refused the stream before opening it (401, 403, 409…). */
    static final class Refused extends IOException {
        private static final long serialVersionUID = 1L;
        final int code;

        Refused(int code) {
            super("HTTP " + code);
            this.code = code;
        }
    }

    private final Socket socket;
    private final InputStream in;
    private final OutputStream out;
    private final Listener listener;
    private final SecureRandom random = new SecureRandom();
    private final ReentrantLock writeLock = new ReentrantLock();
    private volatile long lastInbound;
    private volatile boolean closed;

    private WsClient(Socket s, InputStream in, Listener l) throws IOException {
        socket = s;
        this.in = in;
        out = s.getOutputStream();
        listener = l;
        lastInbound = System.nanoTime() / 1_000_000;
    }

    /** Opens the connection and starts reading; throws {@link Refused} for a non-101 answer. */
    static WsClient connect(String url, String token, int timeoutMs, Listener l) throws IOException {
        String[] p = Protocol.splitWs(url);
        if (p == null) throw new IOException("bad address");
        Socket s = new Socket();
        try {
            s.setTcpNoDelay(true);
            s.connect(new InetSocketAddress(p[0], Integer.parseInt(p[1])), timeoutMs);
            s.setSoTimeout(timeoutMs);
            byte[] keyBytes = new byte[16];
            new SecureRandom().nextBytes(keyBytes);
            String key = WsFrames.base64(keyBytes);
            OutputStream o = s.getOutputStream();
            o.write(WsFrames.request(p[0], Integer.parseInt(p[1]), p[2], key, token).getBytes(StandardCharsets.ISO_8859_1));
            o.flush();
            InputStream in = new BufferedInputStream(s.getInputStream());
            String head = WsFrames.readHead(in);
            int code = WsFrames.status(head);
            if (code != 101) throw new Refused(code);
            if (!WsFrames.accept(key).equals(WsFrames.headerValue(head, "Sec-WebSocket-Accept"))) throw new IOException("bad accept");
            // reads wait for pings / orders: the silence rule (10 s) is watched by the service
            s.setSoTimeout(0);
            WsClient c = new WsClient(s, in, l);
            Thread t = new Thread(c::readLoop, "ws-read");
            t.setDaemon(true);
            t.start();
            return c;
        } catch (IOException | RuntimeException e) {
            try { s.close(); } catch (IOException ignored) { }
            throw e;
        }
    }

    /** Monotonic ms of the last frame from the PC (or of the handshake). */
    long lastInbound() { return lastInbound; }

    boolean isClosed() { return closed; }

    void sendText(String text) throws IOException {
        byte[] b = text.getBytes(StandardCharsets.UTF_8);
        send(WsFrames.OP_TEXT, b, 0, b.length);
    }

    /** Masks the payload in place (the caller does not reuse it) and sends it as one binary frame. */
    void sendBinary(byte[] payload) throws IOException {
        send(WsFrames.OP_BINARY, payload, 0, payload.length);
    }

    void ping() throws IOException {
        send(WsFrames.OP_PING, new byte[0], 0, 0);
    }

    private void send(int opcode, byte[] b, int off, int len) throws IOException {
        if (closed) throw new IOException("closed");
        byte[] mask = new byte[4];
        random.nextBytes(mask);
        byte[] h = WsFrames.header(opcode, len, mask);
        WsFrames.mask(b, off, len, mask, 0);
        writeLock.lock();
        try {
            out.write(h);
            out.write(b, off, len);
            out.flush();
        } finally {
            writeLock.unlock();
        }
    }

    private void readLoop() {
        String why = "соединение закрыто";
        StringBuilder text = null;
        try {
            while (!closed) {
                WsFrames.Frame f = WsFrames.read(in, MAX_INBOUND);
                lastInbound = System.nanoTime() / 1_000_000;
                switch (f.opcode) {
                    case WsFrames.OP_PING:
                        send(WsFrames.OP_PONG, f.payload, 0, f.payload.length);
                        break;
                    case WsFrames.OP_PONG:
                        break;
                    case WsFrames.OP_CLOSE: {
                        int code = f.payload.length >= 2 ? ((f.payload[0] & 0xFF) << 8) | (f.payload[1] & 0xFF) : 1005;
                        String reason = f.payload.length > 2 ? new String(f.payload, 2, f.payload.length - 2, StandardCharsets.UTF_8) : "";
                        why = reason.isEmpty() ? "ПК закрыл соединение (" + code + ")" : reason;
                        try { send(WsFrames.OP_CLOSE, WsFrames.closePayload(code == 1005 ? 1000 : code, ""), 0, 2); } catch (IOException ignored) { }
                        return;
                    }
                    case WsFrames.OP_TEXT:
                        text = new StringBuilder(new String(f.payload, StandardCharsets.UTF_8));
                        if (f.fin) { listener.onText(text.toString()); text = null; }
                        break;
                    case WsFrames.OP_CONT:
                        if (text != null) {
                            text.append(new String(f.payload, StandardCharsets.UTF_8));
                            if (text.length() > MAX_INBOUND) throw new IOException("message too big");
                            if (f.fin) { listener.onText(text.toString()); text = null; }
                        }
                        break;
                    default:
                        // binary frames from the PC are not part of the protocol: ignored
                        break;
                }
            }
        } catch (IOException e) {
            if (!closed) why = "нет связи с ПК";
        } finally {
            shut();
            listener.onClosed(why);
        }
    }

    /** Sends a close frame (best effort) and drops the socket; the reader reports onClosed. */
    @Override
    public void close() {
        if (closed) return;
        // a writer stuck on a dead network holds the lock: then the socket is just dropped
        boolean free = false;
        try {
            free = writeLock.tryLock(300, TimeUnit.MILLISECONDS);
            if (free) {
                byte[] p = WsFrames.closePayload(1000, "");
                send(WsFrames.OP_CLOSE, p, 0, p.length);
            }
        } catch (IOException | InterruptedException ignored) {
            // already broken
        } finally {
            if (free) writeLock.unlock();
        }
        shut();
    }

    private void shut() {
        closed = true;
        try { socket.close(); } catch (IOException ignored) { }
    }
}
