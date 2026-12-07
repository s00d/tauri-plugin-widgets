# Services, receivers, activities and workers are named in the manifest / by WorkManager.
-keep class git.s00d.widgets.wear.** extends android.app.Service { *; }
-keep class git.s00d.widgets.wear.** extends android.content.BroadcastReceiver { *; }
-keep class git.s00d.widgets.wear.** extends android.app.Activity { *; }
-keep class git.s00d.widgets.wear.WearSourceWorker { *; }
