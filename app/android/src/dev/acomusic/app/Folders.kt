package dev.acomusic.app

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns

/**
 * Gets at folders someone chose, which only Java can do on Android. `platform/android/folders.rs` asks for something,
 * one of a few threads here does it, and answers.
 */
object Folders {
    /** The number of our own question, among those Rune asks. */
    const val CHOSEN = 7301
    private const val READ = Intent.FLAG_GRANT_READ_URI_PERMISSION
    /** Between the parts of an entry, and between entries. No name has these in it. */
    private const val PART = "\u0001"
    private const val END = "\u0002"
    private const val DEEP = 32

    /** Does what is asked, for as long as the app runs. */
    fun work(app: Context) {
        while (true) {
            val (id, what, place, key) = next().split(PART)
            var file = -1
            val words = try {
                when (what) {
                    "pick" -> { Screen.now?.run { runOnUiThread { choose(this) } }; "" }
                    "list" -> list(app, Uri.parse(place))
                    "open" -> {
                        val uri = DocumentsContract.buildDocumentUriUsingTree(Uri.parse(place), key)
                        file = app.contentResolver.openFileDescriptor(uri, "r")?.detachFd() ?: -1
                        ""
                    }
                    // `Installed` answers.
                    "install" -> { Updates.install(app, place, id.toInt()); continue }
                    else -> { app.contentResolver.releasePersistableUriPermission(Uri.parse(place), READ); "" }
                }
            // The folder is gone, or on a card that isn't there. Each app that has files says so in its own way.
            } catch (_: Exception) { null }
            answer(id.toInt(), file, words)
        }
    }

    private fun choose(screen: Activity) {
        val music = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Music")
        val ask = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).putExtra(DocumentsContract.EXTRA_INITIAL_URI, music)
        try { screen.startActivityForResult(ask, CHOSEN) } catch (_: ActivityNotFoundException) { chose(null, null) }
    }

    fun hear(app: Context, uri: Uri?) {
        // Someone went back.
        if (uri == null) return
        // Without this it is only ours until the phone starts again.
        try { app.contentResolver.takePersistableUriPermission(uri, READ) } catch (_: SecurityException) { return chose(null, null) }
        val id = DocumentsContract.getTreeDocumentId(uri)
        val name = try {
            app.contentResolver.query(DocumentsContract.buildDocumentUriUsingTree(uri, id), arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { if (it.moveToFirst()) it.getString(0) else null }
        } catch (_: Exception) { null }
        chose(uri.toString(), name ?: id.substringAfterLast(':').substringAfterLast('/'))
    }

    /** Every file in the folder and in those inside it. */
    private fun list(app: Context, tree: Uri): String {
        val found = StringBuilder()
        val todo = ArrayDeque(listOf(Triple(DocumentsContract.getTreeDocumentId(tree), "", 0)))
        while (todo.isNotEmpty()) {
            val (folder, path, depth) = todo.removeLast()
            val inside = DocumentsContract.buildChildDocumentsUriUsingTree(tree, folder)
            val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED)
            val rows = try { app.contentResolver.query(inside, columns, null, null, null) } catch (e: Exception) { if (depth == 0) throw e else null }
            if (rows == null) { if (depth == 0) throw IllegalStateException() else continue }
            rows.use {
                while (it.moveToNext()) {
                    val id = it.getString(0) ?: continue
                    val name = it.getString(1) ?: continue
                    if (name.startsWith(".")) continue
                    if (it.getString(2) != Document.MIME_TYPE_DIR) found.append(listOf(id, path + name, it.getLong(3), it.getLong(4)).joinToString(PART)).append(END)
                    else if (depth < DEEP) todo.addLast(Triple(id, "$path$name/", depth + 1))
                }
            }
        }
        return found.toString()
    }

    /** Waits for something to do. */
    @JvmStatic private external fun next(): String
    /** `file` is an open one, and without `words` it didn't work. */
    @JvmStatic external fun answer(id: Int, file: Int, words: String?)
    /** Someone chose this folder. Without one, it can't be opened. */
    @JvmStatic private external fun chose(place: String?, name: String?)
}
