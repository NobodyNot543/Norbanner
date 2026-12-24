# Norbanner reads UTF-8. (No accents in this file: Windows PowerShell
# misreads them unless it is saved as "UTF-8 with BOM".)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

# What was saved today; another day starts from zero.
$file = Join-Path $PSScriptRoot 'water.json'
$today = Get-Date -Format 'yyyy-MM-dd'
$count = 0
if (Test-Path $file) {
    $saved = Get-Content $file -Raw | ConvertFrom-Json
    if ($saved.day -eq $today) { $count = $saved.count }
}

# What was clicked, if anything was.
if ($env:NORBANNER_ACTION -eq 'more') {
    $count++
    @{ day = $today; count = $count } | ConvertTo-Json | Set-Content $file
}

$rows = @(@{ text = "$count"; size = 'huge'; center = $true; color = 'accent' })
if ($env:NORBANNER_OPTIONS -split ',' -contains 'goal') {
    $rows += @{ text = 'of 8 glasses'; size = 'small'; center = $true; color = 'soft' }
}
$rows += @{ buttons = @(@{ text = '+1'; action = 'more'; main = $true }) }

@{ again = 60; rows = $rows } | ConvertTo-Json -Compress -Depth 5
