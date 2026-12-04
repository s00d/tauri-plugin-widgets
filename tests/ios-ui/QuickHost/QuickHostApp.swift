import UIKit

/// A tao-shaped host for the quick-action hooks (ios/Sources/QuickActions.swift, compiled in):
/// a scene delegate that implements `scene(_:willConnectTo:options:)` only, hooks installed in
/// `didFinishLaunching` (where Tauri creates the plugin), every delivered shortcut type listed in
/// the `log` label.
enum Delivered {
    static var types: [String] = []
    static var onChange: (() -> Void)?

    static func add(_ item: UIApplicationShortcutItem) {
        types.append(item.type)
        onChange?()
    }
}

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        QuickActionHooks.install(sceneDelegate: QuickSceneDelegate.self, deliver: Delivered.add)
        QuickActionHooks.install(appDelegate: AppDelegate.self, deliver: Delivered.add)
        return true
    }
}

@objc(QuickSceneDelegate)
final class QuickSceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options connectionOptions: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let label = UILabel()
        label.accessibilityIdentifier = "log"
        label.textAlignment = .center
        let show = { label.text = Delivered.types.isEmpty ? "none" : Delivered.types.joined(separator: ",") }
        show()
        Delivered.onChange = show
        let root = UIViewController()
        root.view.backgroundColor = .systemBackground
        label.frame = root.view.bounds
        label.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        root.view.addSubview(label)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = root
        window.makeKeyAndVisible()
        self.window = window
    }
}
