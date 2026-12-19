package ru.ven4tools.docking;

import org.junit.Test;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.StandardCharsets;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

public class Utf8Test {
    @Test public void pcNameUsesPacketLengthAndPreservesUnicode() throws Exception {
        String name = "Пыть-Ях · Ёжик — 25 °C 📨";
        byte[] packet = (name + "stale").getBytes(StandardCharsets.UTF_8);
        assertEquals(name, Http.decodeUtf8(packet, packet.length - 5));
    }

    @Test public void rejectPartialAndMalformedCharacters() {
        byte[] bytes = "Каскад".getBytes(StandardCharsets.UTF_8);
        assertThrows(CharacterCodingException.class, () -> Http.decodeUtf8(bytes, bytes.length - 1));
        assertThrows(CharacterCodingException.class, () -> Http.decodeUtf8(new byte[]{(byte)0xFF}, 1));
    }
}
