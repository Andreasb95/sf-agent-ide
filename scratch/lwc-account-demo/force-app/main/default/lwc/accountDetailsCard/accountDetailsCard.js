import { LightningElement, api, wire } from 'lwc';
import { getRecord, getFieldValue } from 'lightning/uiRecordApi';
import ACCOUNT_NAME from '@salesforce/schema/Account.Name';
import ACCOUNT_INDUSTRY from '@salesforce/schema/Account.Industry';
import ACCOUNT_TYPE from '@salesforce/schema/Account.Type';
import ACCOUNT_ANNUAL_REVENUE from '@salesforce/schema/Account.AnnualRevenue';
import ACCOUNT_PHONE from '@salesforce/schema/Account.Phone';
import ACCOUNT_WEBSITE from '@salesforce/schema/Account.Website';
import ACCOUNT_BILLING_CITY from '@salesforce/schema/Account.BillingCity';
import ACCOUNT_BILLING_COUNTRY from '@salesforce/schema/Account.BillingCountry';

const FIELDS = [
    ACCOUNT_NAME,
    ACCOUNT_INDUSTRY,
    ACCOUNT_TYPE,
    ACCOUNT_ANNUAL_REVENUE,
    ACCOUNT_PHONE,
    ACCOUNT_WEBSITE,
    ACCOUNT_BILLING_CITY,
    ACCOUNT_BILLING_COUNTRY
];

export default class AccountDetailsCard extends LightningElement {
    @api recordId;

    account;
    hasError = false;
    isLoading = true;

    @wire(getRecord, { recordId: '$recordId', fields: FIELDS })
    wiredAccount({ data, error }) {
        if (data) {
            this.account = data;
            this.hasError = false;
            this.isLoading = false;
        } else if (error) {
            this.account = undefined;
            this.hasError = true;
            this.isLoading = false;
        }
    }

    get name() {
        return getFieldValue(this.account, ACCOUNT_NAME);
    }

    get industry() {
        return getFieldValue(this.account, ACCOUNT_INDUSTRY);
    }

    get type() {
        return getFieldValue(this.account, ACCOUNT_TYPE);
    }

    get annualRevenue() {
        return getFieldValue(this.account, ACCOUNT_ANNUAL_REVENUE);
    }

    get hasAnnualRevenue() {
        return this.annualRevenue !== null && this.annualRevenue !== undefined;
    }

    get phone() {
        return getFieldValue(this.account, ACCOUNT_PHONE);
    }

    get hasPhone() {
        return Boolean(this.phone);
    }

    get website() {
        return getFieldValue(this.account, ACCOUNT_WEBSITE);
    }

    get hasWebsite() {
        return Boolean(this.website);
    }

    get billingCity() {
        return getFieldValue(this.account, ACCOUNT_BILLING_CITY);
    }

    get billingCountry() {
        return getFieldValue(this.account, ACCOUNT_BILLING_COUNTRY);
    }
}
