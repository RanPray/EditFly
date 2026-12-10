package com.editfly;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Base64;
import android.view.View;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;

import androidx.core.content.FileProvider;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import androidx.webkit.WebViewAssetLoader;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.RandomAccessFile;
import java.util.HashMap;
import java.util.Map;

/**
 * Hosts the EditFly editor (assets/) in a WebView and gives it a small native bridge
 * for things a WebView cannot do alone: writing large exports to the gallery,
 * sharing .preset files and keeping the screen on while rendering.
 */
public class MainActivity extends Activity {

    private static final int REQ_FILE = 41;
    private static final int REQ_STORAGE = 42;
    private static final int REQ_MIC = 43;
    private PermissionRequest micRequest;
    private static final String HOST = "appassets.androidplatform.net";

    private WebView web;
    private ValueCallback<Uri[]> fileCallback;

    private final Map<Integer, Output> outputs = new HashMap<>();
    private volatile String insetJson = "{\"t\":24,\"r\":0,\"b\":0,\"l\":0,\"k\":0}";

    private void pushInsets() {
        if (web != null) web.evaluateJavascript("window.EFInsets && EFInsets(" + insetJson + ")", null);
    }
    private int nextOutputId = 1;

    private static class Output {
        File file;
        RandomAccessFile raf;
        String name;
        String mime;
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] perms, int[] results) {
        super.onRequestPermissionsResult(code, perms, results);
        if (code == REQ_MIC && micRequest != null) {
            if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) micRequest.grant(new String[]{PermissionRequest.RESOURCE_AUDIO_CAPTURE});
            else micRequest.deny();
            micRequest = null;
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        if (Build.VERSION.SDK_INT < 29
                && checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.WRITE_EXTERNAL_STORAGE}, REQ_STORAGE);
        }

        // Draw behind the status and navigation bars on every Android version (Android 15
        // forces this anyway) and tell the page how big the bars are, so the glass UI can
        // float over content without colliding with the clock or battery icons.
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        getWindow().setStatusBarColor(0x00000000);
        getWindow().setNavigationBarColor(0x00000000);
        if (Build.VERSION.SDK_INT >= 29) getWindow().setNavigationBarContrastEnforced(false);
        if (Build.VERSION.SDK_INT >= 28) {
            getWindow().getAttributes().layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        }
        WindowInsetsControllerCompat wic = WindowCompat.getInsetsController(getWindow(), getWindow().getDecorView());
        wic.setAppearanceLightStatusBars(false);
        wic.setAppearanceLightNavigationBars(false);

        web = new WebView(this);
        web.setBackgroundColor(0xFF0B0B0D);
        web.setOverScrollMode(View.OVER_SCROLL_NEVER);
        setContentView(web);

        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(true);
        s.setTextZoom(100);

        final WebViewAssetLoader loader = new WebViewAssetLoader.Builder()
                .setDomain(HOST)
                .addPathHandler("/assets/", new WebViewAssetLoader.AssetsPathHandler(this))
                .build();

        web.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                return loader.shouldInterceptRequest(request.getUrl());
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                pushInsets();
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri u = request.getUrl();
                if (HOST.equals(u.getHost())) return false;
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, u));
                } catch (ActivityNotFoundException ignored) {
                }
                return true;
            }
        });

        web.setWebChromeClient(new WebChromeClient() {
            // Microphone for voiceover: grant only audio capture, and only after Android grants RECORD_AUDIO.
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                runOnUiThread(() -> {
                    boolean audio = false;
                    for (String r : request.getResources()) if (PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(r)) audio = true;
                    if (!audio) { request.deny(); return; }
                    if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                        request.grant(new String[]{PermissionRequest.RESOURCE_AUDIO_CAPTURE});
                    } else {
                        if (micRequest != null) micRequest.deny();
                        micRequest = request;
                        requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, REQ_MIC);
                    }
                });
            }

            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (fileCallback != null) fileCallback.onReceiveValue(null);
                fileCallback = callback;
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                String[] types = params.getAcceptTypes();
                String accept = types != null && types.length > 0 ? String.join(",", types) : "";
                if (accept.contains("image") || accept.contains("video") || accept.contains("audio")) {
                    i.setType("*/*");
                    i.putExtra(Intent.EXTRA_MIME_TYPES, accept.replace(" ", "").split(","));
                } else {
                    // .preset files have no registered mime type, so allow any file.
                    i.setType("*/*");
                }
                i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
                try {
                    startActivityForResult(i, REQ_FILE);
                } catch (ActivityNotFoundException e) {
                    fileCallback = null;
                    return false;
                }
                return true;
            }
        });

        web.addJavascriptInterface(new Bridge(), "EditFlyNative");

        ViewCompat.setOnApplyWindowInsetsListener(web, (v, insets) -> {
            Insets bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            Insets ime = insets.getInsets(WindowInsetsCompat.Type.ime());
            float d = getResources().getDisplayMetrics().density;
            insetJson = String.format(java.util.Locale.US,
                    "{\"t\":%.1f,\"r\":%.1f,\"b\":%.1f,\"l\":%.1f,\"k\":%.1f}",
                    bars.top / d, bars.right / d, bars.bottom / d, bars.left / d, Math.max(0, ime.bottom - bars.bottom) / d);
            pushInsets();
            return WindowInsetsCompat.CONSUMED;
        });

        if (savedInstanceState != null) web.restoreState(savedInstanceState);
        else web.loadUrl("https://" + HOST + "/assets/index.html");
    }

    @Override
    protected void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        web.saveState(outState);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != REQ_FILE || fileCallback == null) {
            super.onActivityResult(requestCode, resultCode, data);
            return;
        }
        Uri[] result = null;
        if (resultCode == RESULT_OK && data != null) {
            if (data.getClipData() != null) {
                int n = data.getClipData().getItemCount();
                result = new Uri[n];
                for (int k = 0; k < n; k++) result[k] = data.getClipData().getItemAt(k).getUri();
            } else if (data.getData() != null) {
                result = new Uri[]{data.getData()};
            }
        }
        fileCallback.onReceiveValue(result);
        fileCallback = null;
    }

    @Override
    public void onBackPressed() {
        web.evaluateJavascript("window.EditFly && EditFly.onBack ? EditFly.onBack() : false", value -> {
            if (!"true".equals(value)) finish();
        });
    }

    @Override
    protected void onPause() {
        super.onPause();
        web.evaluateJavascript("window.EditFly && EditFly.onPause && EditFly.onPause()", null);
    }

    @Override
    protected void onDestroy() {
        for (Output o : outputs.values()) {
            try { o.raf.close(); } catch (IOException ignored) { }
        }
        web.destroy();
        super.onDestroy();
    }

    private class Bridge {

        @JavascriptInterface
        public int openOutput(String name, String mime) {
            try {
                File dir = new File(getCacheDir(), "exports");
                if (!dir.exists() && !dir.mkdirs()) return -1;
                // Drop finished exports from earlier runs; 4K files are large.
                File[] old = dir.listFiles();
                if (old != null && outputs.isEmpty()) for (File f : old) //noinspection ResultOfMethodCallIgnored
                    f.delete();
                Output o = new Output();
                o.name = name.replaceAll("[\\\\/:*?\"<>|]", "_");
                o.mime = mime;
                o.file = new File(dir, o.name);
                if (o.file.exists() && !o.file.delete()) return -1;
                o.raf = new RandomAccessFile(o.file, "rw");
                synchronized (outputs) {
                    int id = nextOutputId++;
                    outputs.put(id, o);
                    return id;
                }
            } catch (IOException e) {
                return -1;
            }
        }

        /** Writes base64 bytes at an absolute file position (the MP4 muxer seeks back to patch headers). */
        @JavascriptInterface
        public boolean write(int id, String base64, double position) {
            Output o;
            synchronized (outputs) { o = outputs.get(id); }
            if (o == null) return false;
            try {
                byte[] bytes = Base64.decode(base64, Base64.DEFAULT);
                o.raf.seek((long) position);
                o.raf.write(bytes);
                return true;
            } catch (IOException e) {
                return false;
            }
        }

        /**
         * Closes an output. target: "gallery" (videos to Movies/EditFly), "photo" (photos and
     * Live Photos to Pictures/EditFly), "downloads"
         * (files to Download/EditFly), "share" (opens the share sheet). Returns "" on failure.
         */
        @JavascriptInterface
        public String closeOutput(int id, String target) {
            Output o;
            synchronized (outputs) { o = outputs.remove(id); }
            if (o == null) return "";
            try {
                o.raf.close();
                if ("discard".equals(target)) {
                    //noinspection ResultOfMethodCallIgnored
                    o.file.delete();
                    return "";
                }
                if ("share".equals(target)) {
                    share(o);
                    return o.file.getName();
                }
                String where = copyToPublic(o, "gallery".equals(target) ? 1 : "photo".equals(target) ? 2 : 0);
                // Keep the cache copy only for sharing right after a save.
                return where == null ? "" : where;
            } catch (IOException e) {
                return "";
            }
        }

        @JavascriptInterface
        public void shareLast(String name, String mime) {
            Output o = new Output();
            o.file = new File(new File(getCacheDir(), "exports"), name);
            o.mime = mime;
            o.name = name;
            if (o.file.exists()) share(o);
        }

        @JavascriptInterface
        public String insets() {
            return insetJson;
        }

        @JavascriptInterface
        public void keepAwake(boolean on) {
            runOnUiThread(() -> {
                if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            });
        }

        @JavascriptInterface
        public void toast(String msg) {
            runOnUiThread(() -> Toast.makeText(MainActivity.this, msg, Toast.LENGTH_SHORT).show());
        }

        @JavascriptInterface
        public String version() {
            return BuildConfigCompat.VERSION;
        }
    }

    private void share(Output o) {
        Uri uri = FileProvider.getUriForFile(this, "com.editfly.files", o.file);
        Intent send = new Intent(Intent.ACTION_SEND);
        send.setType(o.mime == null || o.mime.isEmpty() ? "application/octet-stream" : o.mime);
        send.putExtra(Intent.EXTRA_STREAM, uri);
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        runOnUiThread(() -> startActivity(Intent.createChooser(send, "Bagikan " + o.name)));
    }

    /** Copies a finished export into shared storage. Returns a display path, or null. */
    private String copyToPublic(Output o, int kind) throws IOException {
        String sub = "EditFly";
        boolean video = kind == 1, photo = kind == 2;
        String dirName = video ? Environment.DIRECTORY_MOVIES : photo ? Environment.DIRECTORY_PICTURES : Environment.DIRECTORY_DOWNLOADS;
        if (Build.VERSION.SDK_INT >= 29) {
            ContentValues v = new ContentValues();
            v.put(MediaStore.MediaColumns.DISPLAY_NAME, o.name);
            v.put(MediaStore.MediaColumns.MIME_TYPE, o.mime);
            Uri collection;
            v.put(MediaStore.MediaColumns.RELATIVE_PATH, dirName + "/" + sub);
            if (video) collection = MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);
            else if (photo) collection = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);
            else collection = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);
            v.put(MediaStore.MediaColumns.IS_PENDING, 1);
            Uri item = getContentResolver().insert(collection, v);
            if (item == null) return null;
            try (OutputStream out = getContentResolver().openOutputStream(item);
                 InputStream in = new FileInputStream(o.file)) {
                if (out == null) return null;
                copy(in, out);
            }
            v.clear();
            v.put(MediaStore.MediaColumns.IS_PENDING, 0);
            getContentResolver().update(item, v, null, null);
            return dirName + "/" + sub + "/" + o.name;
        } else {
            File base = Environment.getExternalStoragePublicDirectory(dirName);
            File dir = new File(base, sub);
            if (!dir.exists() && !dir.mkdirs()) return null;
            File dest = new File(dir, o.name);
            try (OutputStream out = new java.io.FileOutputStream(dest);
                 InputStream in = new FileInputStream(o.file)) {
                copy(in, out);
            }
            if (video || photo) {
                sendBroadcast(new Intent(Intent.ACTION_MEDIA_SCANNER_SCAN_FILE, Uri.fromFile(dest)));
            }
            return dest.getAbsolutePath();
        }
    }

    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] buf = new byte[1 << 16];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
    }

    /** Avoids depending on generated BuildConfig (disabled by default in AGP 8). */
    private static final class BuildConfigCompat {
        static final String VERSION = "1.0.0";
    }
}
