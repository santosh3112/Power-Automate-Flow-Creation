# Builds samples/InvoiceProcessing_Solution.zip from the templates produced by `design`.
# Usage (from pa_governance/):  powershell -File samples/build_sample_solution.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$tpl = Join-Path $root "output/design/invoice-processing/templates"
$work = Join-Path $root "output/_zipwork"
$zip = Join-Path $PSScriptRoot "InvoiceProcessing_Solution.zip"

Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$work/Workflows" | Out-Null

$guid = "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE"
Copy-Item "$tpl/cloud_flow_template.json" "$work/Workflows/InvoiceProcessing_Main-$guid.json"
$pad = [System.Security.SecurityElement]::Escape((Get-Content "$tpl/pad_template.robin" -Raw))

@'
<?xml version="1.0" encoding="utf-8"?>
<ImportExportXml><SolutionManifest>
  <UniqueName>InvoiceProcessing</UniqueName>
  <LocalizedNames><LocalizedName description="Invoice Processing" languagecode="1033" /></LocalizedNames>
  <Version>1.0.0.1</Version><Managed>0</Managed>
  <Publisher><UniqueName>pa</UniqueName><CustomizationPrefix>pa</CustomizationPrefix></Publisher>
</SolutionManifest></ImportExportXml>
'@ | Set-Content "$work/solution.xml" -Encoding UTF8

@"
<?xml version="1.0" encoding="utf-8"?>
<ImportExportXml>
  <Workflows>
    <Workflow WorkflowId="{11111111-1111-1111-1111-111111111111}" Name="InvoiceProcessing_Main">
      <JsonFileName>/Workflows/InvoiceProcessing_Main-$guid.json</JsonFileName><Category>5</Category><StateCode>1</StateCode>
    </Workflow>
    <Workflow WorkflowId="{22222222-2222-2222-2222-222222222222}" Name="InvoiceProcessing_Desktop">
      <Category>6</Category><ClientData>$pad</ClientData>
    </Workflow>
  </Workflows>
  <EnvironmentVariableDefinitions>
    <EnvironmentVariableDefinition schemaname="pa_InvoiceProcessing_MaxRetryCount"><type>100000001</type><defaultvalue>3</defaultvalue></EnvironmentVariableDefinition>
    <EnvironmentVariableDefinition schemaname="pa_InvoiceProcessing_SupportMailbox"><type>100000000</type><defaultvalue>support@contoso.com</defaultvalue></EnvironmentVariableDefinition>
  </EnvironmentVariableDefinitions>
  <connectionreferences>
    <connectionreference connectionreferencelogicalname="pa_shared_office365"><connectorid>/providers/Microsoft.PowerApps/apis/shared_office365</connectorid></connectionreference>
  </connectionreferences>
</ImportExportXml>
"@ | Set-Content "$work/customizations.xml" -Encoding UTF8

Remove-Item $zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path "$work/*" -DestinationPath $zip
Remove-Item $work -Recurse -Force
Write-Output "Wrote $zip"
