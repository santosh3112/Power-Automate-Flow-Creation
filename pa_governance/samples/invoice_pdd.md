# Invoice Processing

Process Name: Invoice Processing
Description: Reads supplier invoices from the AP mailbox, validates them, posts them to SAP and archives the PDF.
Trigger: Email arrives in the AP mailbox
Systems: Outlook, SAP, SharePoint

## Process Steps
1. Read the invoice email from the AP mailbox
2. Validate the invoice number
3. Log in to SAP and click Post invoice
4. Upload the invoice PDF to SharePoint
5. Send approval request to the manager
6. Send email notification to the requester

## Business Rules
- Invoices above 10000 need manager approval

## Business Exceptions
- Duplicate invoice
- Missing purchase order

## Application Exceptions
- SAP login failure
