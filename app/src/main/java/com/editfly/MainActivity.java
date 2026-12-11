package com.editfly;

import android.app.NativeActivity;
import android.content.Intent;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/**
 * The only Java in EditFly: NativeActivity cannot receive a picked file or a new "Open with"
 * intent, so this hands both to Rust through getIntent(), which the app reads on window focus.
 * It also downloads small files (fonts) for Rust, which has no HTTP client of its own.
 */
public class MainActivity extends NativeActivity {
    private static final int PICK = 7;

    /** Called from Rust: opens the system file picker for .preset, .efek and songs. */
    public void pickFile() {
        runOnUiThread(() -> {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);
            i.setType("*/*");
            try { startActivityForResult(i, PICK); } catch (Exception ignored) { }
        });
    }

    /** Called from Rust off the UI thread: the body of an HTTPS GET, or null. Capped at 20 MB. */
    public byte[] downloadBytes(String url) {
        try {
            HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
            c.setConnectTimeout(15000);
            c.setReadTimeout(30000);
            if (c.getResponseCode() != 200) return null;
            try (InputStream in = c.getInputStream()) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buf = new byte[16384];
                for (int n; (n = in.read(buf)) > 0; ) {
                    out.write(buf, 0, n);
                    if (out.size() > 20 << 20) return null;
                }
                return out.toByteArray();
            }
        } catch (Exception e) {
            return null;
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == PICK && result == RESULT_OK && data != null && data.getData() != null) {
            setIntent(new Intent(Intent.ACTION_VIEW, data.getData()));
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
    }
}
