import android.app.UiAutomation;
import android.graphics.Rect;
import android.view.accessibility.AccessibilityNodeInfo;
import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;

/**
 * Runs in the emulator and tells test_android.py what is on screen, as a screen reader gets it: one line each, box and name.
 *
 * Android's own `uiautomator dump` starts anew for every look and then waits for a screen that stands still. That takes two
 * seconds, and doesn't end well while a song's clock runs. This stays connected and answers in a few hundredths of a second.
 */
public class Look {
    static void walk(AccessibilityNodeInfo node, StringBuilder out) {
        if (node == null) return;
        CharSequence text = node.getText(), label = node.getContentDescription();
        String name = text != null && text.length() > 0 ? text.toString() : label != null ? label.toString() : "";
        if (!name.isEmpty() && node.isVisibleToUser()) {
            Rect at = new Rect();
            node.getBoundsInScreen(at);
            out.append(at.left + " " + at.top + " " + at.right + " " + at.bottom + " " + name.replace("\n", "\\n") + "\n");
        }
        for (int i = 0; i < node.getChildCount(); i++) walk(node.getChild(i), out);
    }

    public static void main(String[] args) throws Exception {
        // What `uiautomator` itself connects with.
        Class<?> shell = Class.forName("com.android.uiautomator.core.UiAutomationShellWrapper");
        Object wrapper = shell.getConstructor().newInstance();
        shell.getMethod("connect").invoke(wrapper);
        UiAutomation screen = (UiAutomation) shell.getMethod("getUiAutomation").invoke(wrapper);
        ServerSocket door = new ServerSocket(Integer.parseInt(args[0]), 5, InetAddress.getByName("127.0.0.1"));
        while (true) {
            try (Socket to = door.accept()) {
                StringBuilder out = new StringBuilder();
                screen.clearCache();
                walk(screen.getRootInActiveWindow(), out);
                to.getOutputStream().write(out.append("that is all\n").toString().getBytes("UTF-8"));
            } catch (IOException gone) { }
        }
    }
}
