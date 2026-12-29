# Indexed ANSI colors let existing output follow live theme changes.
if ($PSStyle) {
    # Older 7.x releases expose only part of the formatting API.
    if ($PSStyle.FileInfo.PSObject.Properties.Name -contains 'Directory') {
        $PSStyle.FileInfo.Directory = $PSStyle.Foreground.Magenta
    }
    if ($PSStyle.Formatting.PSObject.Properties.Name -contains 'TableHeader') {
        $PSStyle.Formatting.TableHeader = $PSStyle.Foreground.Magenta
    }
    if ($PSStyle.Formatting.PSObject.Properties.Name -contains 'FormatAccent') {
        $PSStyle.Formatting.FormatAccent = $PSStyle.Foreground.Magenta
    }
}
if ((Get-Module PSReadLine) -or (Import-Module PSReadLine -PassThru -ErrorAction Ignore)) {
    if ((Get-Command Set-PSReadLineOption -ErrorAction Ignore).Parameters.Keys -contains 'Colors') {
        Set-PSReadLineOption -Colors @{
            Command = 'Magenta'
            Parameter = 'Cyan'
            String = 'Green'
            Operator = 'Gray'
            Variable = 'Yellow'
            Number = 'Cyan'
            Keyword = 'Magenta'
            Comment = 'DarkGray'
            Error = 'Red'
        }
    }
}
