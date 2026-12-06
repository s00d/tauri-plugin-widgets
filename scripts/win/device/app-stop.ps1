# Stop the example builds this pass started (only ours, by path under C:\work\app).
foreach ($p in (Get-Process example, example-notify -ErrorAction SilentlyContinue)) {
  if ($p.Path -like "C:\work\app\*") { "stop $($p.Name) $($p.Id)"; Stop-Process -Id $p.Id }
}
