package dev.datahub.jdbc;

import static dev.datahub.jdbc.ColumnRules.require;

import java.io.*;
import java.nio.ByteBuffer;
import java.nio.file.*;
import java.security.*;
import java.util.*;

import javax.crypto.*;
import javax.crypto.spec.*;

/** 每个文件使用独立的随机盐和密钥。块序号作为 nonce，空块是必须验证的结束标志。 */
final class BackupFile implements AutoCloseable {
    private static final byte[] MAGIC = {'O', 'P', 'S', 'B', 'A', 'K', 1};
    private static final int LIMIT = 16 * 1024 * 1024;
    private final MessageDigest digest = MessageDigest.getInstance("SHA-256");
    private final SecretKey key;
    private long number;
    private final DataInputStream input;
    private final DataOutputStream output;

    BackupFile(Path path, String pass, boolean write) throws Exception {
        require(pass.length() >= 8 && pass.length() <= 256, "备份口令需要 8 到 256 个字符");
        byte[] salt = new byte[32];
        input =
                write
                        ? null
                        : new DataInputStream(
                                new DigestInputStream(
                                        new BufferedInputStream(Files.newInputStream(path)),
                                        digest));
        output =
                write
                        ? new DataOutputStream(
                                new BufferedOutputStream(
                                        Files.newOutputStream(path, StandardOpenOption.CREATE_NEW)))
                        : null;
        try {
            if (write) {
                new SecureRandom().nextBytes(salt);
                output.write(MAGIC);
                output.write(salt);
            } else {
                require(Arrays.equals(input.readNBytes(MAGIC.length), MAGIC), "不支持的备份文件或版本");
                input.readFully(salt);
            }
            var spec = new PBEKeySpec(pass.toCharArray(), salt, 600000, 256);
            try {
                key =
                        new SecretKeySpec(
                                SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256")
                                        .generateSecret(spec)
                                        .getEncoded(),
                                "AES");
            } finally {
                spec.clearPassword();
            }
        } catch (Exception ex) {
            close();
            throw ex;
        }
    }

    private byte[] transform(int mode, byte[] data) throws GeneralSecurityException {
        var cipher = Cipher.getInstance("AES/GCM/NoPadding");
        var nonce = ByteBuffer.allocate(12).putInt(1).putLong(number++).array();
        cipher.init(mode, key, new GCMParameterSpec(128, nonce));
        cipher.updateAAD(MAGIC);
        return cipher.doFinal(data);
    }

    void put(byte[] plain) throws Exception {
        require(plain.length <= LIMIT, "单条记录或表结构超过 16 MiB，请使用原生备份");
        byte[] data = transform(Cipher.ENCRYPT_MODE, plain);
        output.writeInt(data.length);
        output.write(data);
    }

    byte[] next() throws Exception {
        int size = input.readInt();
        require(size >= 16 && size <= LIMIT + 16, "备份块长度异常");
        byte[] bytes = new byte[size];
        input.readFully(bytes);
        return transform(Cipher.DECRYPT_MODE, bytes);
    }

    String finish() throws Exception {
        require(next().length == 0 && input.read() == -1, "备份结束标记异常");
        return HexFormat.of().formatHex(digest.digest());
    }

    public void close() throws IOException {
        if (input != null) input.close();
        if (output != null) output.close();
    }
}
