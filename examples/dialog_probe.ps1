# Zkušební okno pro test zavírání v src/closing.rs. Použití: dialog_probe.ps1 <ulozit|drzi|visi> <soubor>
param([string]$Mode, [string]$File)
Add-Type -AssemblyName System.Windows.Forms
$form = New-Object Windows.Forms.Form
$form.Text = "Dopis - Jarvis probe"
$form.Width = 420; $form.Height = 160
$form.Add_FormClosing({
    param($sender, $e)
    if ($Mode -eq 'drzi') { $e.Cancel = $true; return }
    $text = "Do you want to save changes to Dopis?"
    $answer = [Windows.Forms.MessageBox]::Show($form, $text, "Jarvis probe", 'YesNoCancel')
    if ($answer -eq 'Cancel') { $e.Cancel = $true; return }
    if ($answer -eq 'No') { return }
    $save = New-Object Windows.Forms.SaveFileDialog
    $save.InitialDirectory = Split-Path $File
    $save.DefaultExt = "txt"; $save.Filter = "Text|*.txt"
    if ($save.ShowDialog($form) -ne 'OK') { $e.Cancel = $true; return }
    Set-Content -LiteralPath $save.FileName -Value "zkouska"
})
if ($Mode -eq 'visi') { $form.Add_Shown({ $form.Refresh(); $end = (Get-Date).AddSeconds(40); while ((Get-Date) -lt $end) { } }) }
[void]$form.ShowDialog()
