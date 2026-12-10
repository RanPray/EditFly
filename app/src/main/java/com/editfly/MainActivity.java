package com.editfly;

import android.app.NativeActivity;
import android.content.Intent;

/**
 * The only Java in EditFly: NativeActivity cannot receive a picked file or a new "Open with"
 * intent, so this hands both to Rust through getIntent(), which the app reads on window focus.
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
