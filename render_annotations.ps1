param([Parameter(Mandatory=$true)][string]$SpecPath,
      [Parameter(Mandatory=$true)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function Get-Color([string]$value) {
    $red = [Convert]::ToInt32($value.Substring(1,2),16)
    $green = [Convert]::ToInt32($value.Substring(3,2),16)
    $blue = [Convert]::ToInt32($value.Substring(5,2),16)
    $alpha = if ($value.Length -eq 9) { [Convert]::ToInt32($value.Substring(7,2),16) } else { 255 }
    return [System.Drawing.Color]::FromArgb($alpha,$red,$green,$blue)
}

try {
    $spec = Get-Content -LiteralPath $SpecPath -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($layer in $spec.layers) {
        $path = Join-Path $OutputDirectory $layer.filename
        if (Test-Path -LiteralPath $path) { throw "Refusing to overwrite: $path" }
        $bitmap = [System.Drawing.Bitmap]::new([int]$spec.width,[int]$spec.height,[System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.Clear([System.Drawing.Color]::Transparent)
            $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
            $graphics.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            foreach ($item in $layer.annotations) {
                $pen = [System.Drawing.Pen]::new((Get-Color $item.color),[single]$item.stroke)
                $brush = [System.Drawing.SolidBrush]::new((Get-Color $item.color))
                $fill = $null; $font = $null; $background = $null; $arrow = $null
                try {
                    if ($item.fill) { $fill = [System.Drawing.SolidBrush]::new((Get-Color $item.fill)) }
                    switch ($item.type) {
                        'text' {
                            $font = [System.Drawing.Font]::new('Segoe UI',[single]$item.size,[System.Drawing.FontStyle]::Bold,[System.Drawing.GraphicsUnit]::Pixel)
                            $measured = $graphics.MeasureString([string]$item.text,$font)
                            $padding = [single]$item.padding
                            $width = $measured.Width + 2*$padding
                            $height = $measured.Height + 2*$padding
                            if ($item.x + $width -gt $spec.width -or $item.y + $height -gt $spec.height) {
                                throw 'Text and its padding must fit within the cropped image.'
                            }
                            if ($item.background) {
                                $background = [System.Drawing.SolidBrush]::new((Get-Color $item.background))
                                $graphics.FillRectangle($background,[single]$item.x,[single]$item.y,[single]$width,[single]$height)
                            }
                            $graphics.DrawString([string]$item.text,$font,$brush,[single]($item.x+$padding),[single]($item.y+$padding))
                        }
                        'arrow' {
                            $arrow = [System.Drawing.Drawing2D.AdjustableArrowCap]::new(4,6,$true)
                            $pen.CustomEndCap = $arrow
                            $graphics.DrawLine($pen,[single]$item.from[0],[single]$item.from[1],[single]$item.to[0],[single]$item.to[1])
                        }
                        'rectangle' {
                            if ($fill) { $graphics.FillRectangle($fill,[single]$item.x,[single]$item.y,[single]$item.width,[single]$item.height) }
                            $half = $item.stroke/2
                            $graphics.DrawRectangle($pen,[single]($item.x+$half),[single]($item.y+$half),[single]([Math]::Max(0,$item.width-$item.stroke)),[single]([Math]::Max(0,$item.height-$item.stroke)))
                        }
                        'circle' {
                            if ($fill) { $graphics.FillEllipse($fill,[single]$item.x,[single]$item.y,[single]$item.width,[single]$item.height) }
                            $half = $item.stroke/2
                            $graphics.DrawEllipse($pen,[single]($item.x+$half),[single]($item.y+$half),[single]([Math]::Max(0,$item.width-$item.stroke)),[single]([Math]::Max(0,$item.height-$item.stroke)))
                        }
                        'symbol' {
                            $x = [single]$item.x; $y = [single]$item.y
                            $w = [single]$item.width; $h = [single]$item.height
                            $pen.StartCap = $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
                            switch ($item.symbol) {
                                'check' {
                                    $graphics.DrawLine($pen,($x+.15*$w),($y+.5*$h),($x+.4*$w),($y+.78*$h))
                                    $graphics.DrawLine($pen,($x+.4*$w),($y+.78*$h),($x+.87*$w),($y+.18*$h))
                                }
                                'cross' {
                                    $graphics.DrawLine($pen,($x+.2*$w),($y+.2*$h),($x+.8*$w),($y+.8*$h))
                                    $graphics.DrawLine($pen,($x+.2*$w),($y+.8*$h),($x+.8*$w),($y+.2*$h))
                                }
                                'plus' {
                                    $graphics.DrawLine($pen,($x+.15*$w),($y+.5*$h),($x+.85*$w),($y+.5*$h))
                                    $graphics.DrawLine($pen,($x+.5*$w),($y+.15*$h),($x+.5*$w),($y+.85*$h))
                                }
                            }
                        }
                    }
                } finally {
                    foreach ($resource in @($pen,$brush,$fill,$font,$background,$arrow)) {
                        if ($null -ne $resource) { $resource.Dispose() }
                    }
                }
            }
            $bitmap.Save($path,[System.Drawing.Imaging.ImageFormat]::Png)
        } finally { $graphics.Dispose(); $bitmap.Dispose() }
    }
} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }
